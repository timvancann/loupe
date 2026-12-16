# loupe v1 design

## Goal

loupe is a local desktop app for dbt open-source users that does what the dbt platform does for "see and run my models": browse a project like dbt's Catalog, follow model and column lineage, run and build from one command bar with live per-model status, and study past runs. It is a viewer and a runner. Writing SQL happens in the user's own editor; loupe notices the change and stays current.

It targets dbt v2 (dbt-oss and full dbt), runs the dbt in the project's own uv environment, and is built as a Rust backend in a Tauri shell with a Svelte frontend. Lean means: no Python in loupe, no server, no background services, a small binary and a UI that stays responsive while dbt runs.

**Out of scope for v1:** editing files (never planned), git UI, terminal, installing or managing dbt or Python, dbt-core 1.x support, metrics and the semantic layer, dbt Charts, AI features, scheduling, the package manager, multi-user or hosted use, computing column lineage ourselves.

**Later, after v1:** build what my branch changed (`state:modified+` with defer), compare changes against prod, health and coverage checks (dbt_project_evaluator's graph rules), source freshness, side-by-side unit test failures, defer to a git ref instead of a folder.

## Decisions

**D1. Stack: Rust + Tauri 2 + Svelte 5.** Everything loupe does is run a subprocess, read JSON and parquet files, watch files and keep a little state. Rust does all of that natively and ships as one binary with the shell. Tauri's own IPC replaces an HTTP server. *Rejected:* Python/FastAPI (wickd's stack: a frozen interpreter in the bundle, HTTP and SSE between UI and backend, the slowness we set out to fix), Electron (size).

**D2. Frontend: SvelteKit with `adapter-static` in SPA mode.** It is the template Tauri documents, and it gives routing for the few pages v1 has. *Rejected:* plain Vite + Svelte with a hand-rolled router (saves little, costs a router).

**D3. dbt v2 only.** The artifacts and log events loupe relies on (§4, §5) are verified on dbt-oss 2.0.15. *Rejected:* also supporting dbt-core 1.x (different install story, several features need v2's parquet artifacts).

**D4. dbt comes from the project's uv environment, and loupe never installs anything.** loupe finds the uv project and runs its `.venv/bin/dbt`. If it is missing, loupe says so and names the command to run (`uv sync`). *Rejected:* a managed environment (wickd's approach and the root of its onboarding pain), running `uv sync` for the user (they said: assume dbt is installed).

**D5. Live run status from `--log-format json`.** dbt v2 emits `NodeStart`, `NodeFinished` and `CommandCompleted` as JSON lines with unique_id, status and timings, in dbt-oss too. The parser sits behind one module so switching to dbt's OTel output is a local change. *Rejected for v1:* OTel JSONL (the native, additive-only format, but span pairing adds work and the JSON layer is enough today), scraping human-readable lines (wickd's approach, broke on v2).

**D6. Column lineage is read from full dbt's parquet file, never computed.** Full dbt writes `target/info_schema/v1/dbt.column_lineage.parquet`; dbt-oss writes the same file empty. loupe reads it when it has rows and otherwise explains that column lineage needs full dbt, which is free to use locally. *Rejected for v1:* our own lineage engine over compiled SQL (the hardest part of the project, weakest for Snowflake). It stays a later option behind the same interface (§6.3).

**D7. Parquet is read with the `parquet` crate (arrow-rs).** loupe reads a handful of known tables, so a reader is enough. *Rejected:* the `duckdb` crate (a bundled database engine for a few table reads, larger binary and build).

**D8. The lineage view shows a neighbourhood, never the whole project.** It opens at two levels up and down from the focused model and grows when the user expands a node. A neighbourhood stays well under a few hundred nodes, so plain Svelte components render it. *Rejected:* rendering the full DAG (pointless at 2000 nodes, and the reason for canvas/WebGL work we don't need).

**D9. loupe keeps the manifest current by running `dbt parse` after file saves.** It watches the project's `.sql` and `.yml` files and runs a debounced `dbt parse`, after any dbt command already running for that project (§7). It also watches `target/` so runs started from a terminal show up. *Rejected:* only reloading when the user runs something (the view would go stale while editing in another editor, which is the main way loupe is used).

**D10. Run history lives in SQLite (`rusqlite`) in the app data folder.** `run_results.json` is overwritten by every run, so loupe stores each invocation and its node results. *Rejected:* keeping copies of `run_results.json` files (no querying across runs for per-model trends).

**D11. Streaming uses Tauri events, batched.** A run's progress reaches the UI as Tauri app events named per project, flushed at most every 100 ms as one batch of status changes and log lines. Events (not a per-call `Channel`) so a page opened mid-run can subscribe and ask for the current state. The backend owns run state; the UI renders what it is sent. *Rejected:* one event per log line (wickd's pattern, a likely cause of its lag), the UI deriving status from raw logs, a `Channel` per run (lost when the page that started the run unmounts).

**D12. One dbt process per project at a time.** Commands for a project queue behind a per-project lock, like wickd. dbt isn't safe to run concurrently in one project (shared `target/`). Different projects run in parallel.

**D13. License: MIT.** Same as wickd, which loupe borrows ideas and possibly code from (keeping wickd's copyright notice on anything copied). *Rejected:* Apache 2.0.

**D14. "Open in Zed" is in, editing stays out.** A model page action runs `zed <file>:<line>` (falling back to the OS default app when `zed` isn't on PATH). Handing a file to the user's editor is the shortest path back to writing, and it keeps loupe a viewer. *Rejected:* no editor hand-off (the user would copy paths by hand).

**D15. The UI follows `2026-12-10-loupe-v1-ux.md`.** Layout, keys, live run feedback, palette and type are specified there; §5 lists what each page shows.

## Design

### 1. Components

```
src-tauri/            Rust: the app
  project/            discovery, uv environment, .env, profiles/targets
  dbt/                process runner, JSON log parser, run state
  artifacts/          manifest, run_results, catalog, info_schema parquet
  index/              in-memory project index: graph, columns, search
  store/              SQLite: projects, runs, node results, query history
  watch/              file watcher, debounced parse
  commands.rs         Tauri commands (the UI's whole API)
src/                  SvelteKit SPA
  routes/             project list, project home, model page, runs, run detail, SQL console
  lib/                typed wrappers around Tauri commands, stores, lineage layout
```

### 2. Projects and environment

1. **Adding projects.** The user picks a folder. loupe finds every `dbt_project.yml` under it, skipping `target/`, `dbt_packages/`, `.venv/`, `node_modules/` and hidden folders, and stores each project's path in SQLite.
2. **uv environment.** From the project folder upward, stopping at the git repo root (or checking only the project folder when it isn't in a repo), loupe looks for a `pyproject.toml`. The first folder that has one is the environment root, and dbt is `<root>/.venv/bin/dbt`. No `pyproject.toml`, or no dbt binary: the project shows "dbt not found" with the path it checked and the hint `uv sync`.
3. **dbt flavour.** `dbt --version` is run once per binary (cached by path and modification time). loupe records the version and whether it is dbt-oss or full dbt. If the version is below 2.0, the project shows "loupe needs dbt v2".
4. **Environment variables.** Every dbt process gets loupe's own environment, then the variables from the first `.env` found by the same upward search as §2.2 (parsed with `dotenvy`, values from `.env` win). Nothing else is layered in v1.
5. **Targets.** Target names come from `profiles.yml` in the project folder, else `~/.dbt/profiles.yml`, for the profile named in `dbt_project.yml`. The chosen target is stored per project and passed as `--target`. No choice means dbt's default.

### 3. Running dbt

1. **Invocation.** `tokio::process::Command` with the binary from §2.2, cwd at the project folder, and `--log-format json` added to every command. loupe adds no other flags except `--target` (§2.5) and, when defer is on, `--defer --state <dir>` (§3.5).
2. **Command bar.** One input on every project page that takes a dbt command as typed (`build -s +orders`, `test -s tag:daily`). Model pages also offer one-click Build, Run and Test with upstream, only or downstream selection. Both end up in the same runner.
3. **Run state.** The runner parses each stdout line as JSON. `NodeStart` marks a node running, `NodeFinished` sets its final status and timing, `CommandCompleted` ends the run. Lines that aren't JSON go to the run's raw log. The run state (per-node status, counts, elapsed time) lives in the backend and is pushed to the UI as batches (D11). On exit loupe reads `run_results.json` and stores the invocation (command, target, start, end, exit code, git commit if any) and one row per node result in SQLite.
4. **Cancel.** SIGINT to the process group, then SIGKILL after 5 seconds. The run is stored as cancelled with whatever results arrived.
5. **Defer.** Per project the user can set a folder holding a production `manifest.json`. A toggle in the command bar adds `--defer --state <folder>` to run, build, test and show. The toggle state is visible on every run in history.
6. **Errors.** A missing binary, a failed start or a non-zero exit with no `CommandCompleted` shows as a failed run with the last 200 log lines. loupe never retries on its own.

### 4. Artifacts and the index

1. **Sources.** `target/manifest.json` (nodes, sources, tests, exposures, dependencies, raw and compiled code), `target/run_results.json` (latest results), `target/catalog.json` when present (column types from the warehouse), and from `target/info_schema/v1/`: `dbt.node_columns.parquet` (declared, inferred and actual column types) and `dbt.column_lineage.parquet` (§6.3).
2. **Loading.** Artifacts are parsed with `serde` on a background thread. The previous index stays in use until the new one is complete, then is swapped in one step, so the UI never sees a half-loaded project.
3. **Index.** Per project: the node graph (parents and children by unique_id), tests per node with their latest status, columns per node with descriptions and types (manifest descriptions merged with catalog or parquet types), and a search index.
4. **Search.** Fuzzy matching (`nucleo`) over node names, column names and descriptions, run in Rust. Results say what matched (name, column or description) and link to the model page.
5. **Freshness of the view.** The watcher (§7) triggers a reload when any of these files change. The UI shows when the manifest was last parsed.

### 5. Pages

1. **Project list.** Projects with their dbt version, environment status and the latest run's outcome.
2. **Project home.** Needs attention (nodes whose latest status is error, fail or warn), recently edited files (from the watcher, with parse state), and recent runs.
3. **Model page.** Header with name, materialization, relation, latest status and duration, test pass count and documented-column count. Tabs: *Overview* (description, parents and children, tests with latest results, recent runs of this model with a duration trend), *Lineage* (full height, §6.1), *Code* (source and compiled SQL, read-only; compiled code is marked stale when the source file is newer, with a Compile action), *Columns* (name, type, description, tests, and column lineage per §6.3), *Data* (preview, §5.6). The same page serves sources, seeds and snapshots with the tabs that apply.
4. **Runs.** History of invocations: command, target, defer, status, duration, counts.
5. **Run detail.** Per-node results, the raw log, and a timing chart: one bar per node from its execute start to end, grouped by dbt thread, with the critical path highlighted. The critical path is the chain of dependent nodes whose finish times add up to the run's wall time, computed from the graph and the node timings.
6. **Data preview and SQL console.** Preview runs `dbt show --select <node> --limit 100 --output json`. The console runs `dbt show --inline <sql> --limit <n> --output json`, autocompletes `ref()` and `source()` names from the index, and keeps a query history per project in SQLite. Both go through the runner and its per-project lock.

### 6. Lineage

1. **Model lineage.** Opening a model shows its neighbourhood `2+model+2`. Each node can be expanded one level up or down. A lens control colours nodes by resource type, materialization, latest status or layer (staging, intermediate, marts, from the folder names). Layout with `elkjs` (layered), rendered with `@xyflow/svelte`.
2. **Navigation.** Clicking a node selects it and shows a summary; double-click opens its model page. Back and forward follow page history.
3. **Column lineage.** Behind one Rust interface: `column_lineage(node, column) -> {upstream, downstream}` with each edge's evolution (passthrough, rename, transformation). v1 implements it by reading `dbt.column_lineage.parquet`. When that file is missing or empty, the Columns tab says column lineage needs full dbt and offers *Refresh lineage*, which runs `dbt compile --generate-info-schema --static-analysis strict` through the runner. With dbt-oss that command finishes but writes no rows, and loupe shows dbt's own message about the missing static analysis engine. loupe never adds these flags to the user's own commands.

### 7. Watching

`notify` watches each open project folder recursively, ignoring `target/` except the artifact files in §4.1, plus `dbt_packages/`, `.venv/` and `.git/`. A change to a `.sql`, `.yml` or `.yaml` file schedules `dbt parse` 500 ms after the last change. If a command is running for that project, the parse waits for it and runs once afterwards. A change to an artifact file reloads the index (§4.2).

### 8. UI to backend interface

All calls are Tauri commands returning typed results. The TypeScript types mirror the Rust types by hand in v1, kept in one file (`src/lib/api.ts`); generating them with `specta` is a later improvement. Runs return an id at once and report through events (D11); previews and SQL queries are awaited commands. Every error that reaches the UI carries a message written for the user and, where it helps, the dbt output that caused it.

### 9. Performance budget

Measured on a generated DuckDB project of 2000 models:

- Opening a model page from search: under 100 ms.
- Index rebuild after a parse: under 1 s, without blocking the UI.
- During a 2000-node build: UI updates at most 10 times a second, scrolling and navigation stay at 60 fps.
- App start to project list: under 1 s.

### 10. Testing

- **Rust unit tests** on the parsers, with fixtures recorded from dbt-oss 2.0.15: JSON log lines, `manifest.json`, `run_results.json`, the parquet files. Column lineage parsing gets a small parquet fixture written by the test itself, since dbt-oss produces none.
- **Integration tests** run real dbt-oss against a DuckDB fixture project in the repo (its own uv project in `tests/fixture/`), covering run state, cancel, defer and history storage.
- **Frontend:** `svelte-check` and Vitest for pure logic (lineage neighbourhood, lens colouring, critical path if it lives in TypeScript).
- **Performance:** a generator script for the 2000-model DuckDB project, and a scripted build that checks the §9 numbers.
- No private project artifacts in the repo.

### 11. Packaging

`cargo tauri build` for macOS (Apple Silicon) first, signed ad hoc for local use. Nothing in the design is macOS-only, so Linux and Windows builds stay possible.

### 12. Corrections from review

The implementation plan's "Review rulings" section (watcher scope, JSON log handling, `dbt show` parsing, artifacts rewritten by show and parse, queueing, process groups, event sequencing) refines §3, §4 and §7 and wins where they differ.

## Open questions

1. **`--static-analysis strict` side effects.** Does the lineage refresh compile fail on SQL the static analysis can't handle, or only warn? This decides whether *Refresh lineage* needs a "partial lineage" state. Checked with full dbt during the first prototype.
