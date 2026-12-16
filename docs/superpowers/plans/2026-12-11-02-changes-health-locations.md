# Changes, Health and Artifact Locations Implementation Plan

**Goal:** three new capabilities in loupe:
- a Changes page: what changed, its impact, and building exactly that slice;
- a Health page: connection, freshness and schema drift;
- artifact locations: runs imported from a dbt `--metadata-dir` folder, shown next to local runs.

**Architecture:**
- Three new backend modules (`changes/`, `health/`, `locations/`) with pure logic, tested without dbt.
- Thin async glue in `core.rs` that reuses the runner, the per-project dbt lock, `capture` and `drain_parse`.
- One SQLite migration step.
- On the frontend: two new routes, one popover, and badges in existing components. All of it is mock-first in `api.ts`, so the UI can be built in the browser.

**Tech Stack:**
- Rust: tokio, rusqlite, serde, `parquet` (already a dependency), `walkdir` (new), `tar` (new, to extract `git archive` output).
- Frontend: Svelte 5 and Vitest.
- No libgit2 and no cloud SDKs: git runs as a process.

**Specs:**
- `docs/superpowers/specs/2026-12-11-loupe-changes-health-design.md`, all of it;
- `docs/superpowers/specs/2026-12-11-loupe-artifact-locations-design.md`, all of it.

## Global Constraints

- **Never write into the project folder, `dbt_packages/` or `.git`.** Internal dbt calls write only below the app cache dir. Health checks are the exception: they are user-started dbt runs that write `target/` as dbt does.
- **Internal calls** (the base parse, the change-set `dbt ls`) go through `Core::capture` under the project's dbt lock, never create a history entry, and call `drain_parse` afterwards.
- **User-visible runs** (Build changed or impacted, the Health checks) go through `start_run` and appear in history.
- **Defer:** `build_changes` decides defer explicitly (changes spec D5). A git base never defers. The runner's automatic defer must be bypassable for these runs.
- **Flags:** user-typed commands still only get `--target` and the defer flags. Internal calls may add `--state`, `--target-path`, `--packages-install-path`, `--profiles-dir`, `--output` and `--resource-type`. `--favor-state` is accepted by dbt 2.0.18 even though `--help` doesn't list it.
- **`dbt ls --log-format json`:** rows arrive as JSON strings in `data.msg` of events with code `Z052`.
- **User-facing text:** no em-dashes, no emoji, no interpuncts as separators. Status is never shown by colour alone. No gradients. No coloured left-edge bar for selection. Badges are bordered, never filled.
- **Commits:**
  - one commit per task, conventional message;
  - no `Co-Authored-By`;
  - commit with `git -c commit.gpgsign=false commit` (1Password signing is unavailable);
  - edit files with the editor tools, never with shell redirection.
- **Gate before every commit:**
  - `cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings`;
  - `npm test && npm run check`;
  - `cargo fmt --check` may still flag `build.rs` and `dbt/log.rs`; that predates this work.
- **The reference project** is read-only:
  - you may read files and run `dbt parse` or `dbt ls` only in a scratch copy under `/tmp/loupe-fixtures/`;
  - never run build, run, test, show, docs, freshness or debug against the reference project (they hit a real Snowflake).
  - The DuckDB fixture project `src-tauri/tests/fixture_project` may be run freely in a scratch copy.

## Review rulings (2026-12-11, supersede anything below that conflicts)

A technical review and a UX review of this plan found these points. The tasks follow them.

### Sequencing

1. **Phase A (one agent): Tasks 1 and 2, plus every shared edit up front.** That covers:
   - the Cargo dependencies (`tar`, `walkdir`; `arrow` only as a dev-dependency for fixtures);
   - empty module files with their `mod` lines (`changes/{git,base,compute}.rs`, `health/{freshness,drift,connection}.rs`, `locations/scan.rs`);
   - core submodules `src-tauri/src/core/{changes,health,locations}.rs`, each holding `impl Core` stubs (child modules see core.rs's private fields);
   - every command and its registration in lib.rs;
   - all `api.ts` functions and all mocks;
   - `changesHref` and `healthHref` in `src/lib/paths.ts`;
   - the TopBar tabs.
2. **Phase B (two agents in parallel, disjoint files):**
   - **Backend agent:** Tasks 3 to 8. Glue goes only in its own core submodule file.
   - **Frontend agent:** Tasks 9, 10 and 12, then 11. Only Task 11 edits `ModelHeader.svelte` (both chip kinds).
   - Each agent runs only its own half of the gate (cargo, or npm) and commits with explicit paths (`git add <paths>`), never `-A`.
3. **Phase C (one agent):** Task 13 and the release.

### Backend

4. **Imported runs never leak into local state.**
   - `latest_statuses`, `latest_runs` and the queries behind `notBuilt`, `failing` and drift staleness filter on `source = 'local'`.
   - `list_runs` orders by `COALESCE(started_at,'9999') DESC, id DESC` (queued runs have no `started_at` and stay on top).
   - The run pill's `latestRun` comes from `store::latest_local_run`.
   - Imported runs never call `rt.record_results`.
5. **Git never writes.** Every git call sets `GIT_OPTIONAL_LOCKS=0`. `git status` paths are relative to the repo root, so strip the prefix. An untracked rename stays a delete plus an add.
6. **Defer lives in `start_run`, not `final_args` callers.**
   - Add `start_run_with(id, args, display, DeferMode::{Auto, Off, On(PathBuf)})`; `start_run` calls it with `Auto`, which keeps today's `ctx.defer_state()`.
   - `final_args` gains `favor_state: bool`, which appends `--favor-state` after `--defer`.
   - `build_command` never emits defer flags itself. The display string comes from the same `final_args` output, so `deferred` is stored correctly.
   - Note in the Changes help text: `DBT_DEFER` or `DBT_STATE` in `.env` can still make dbt defer.
7. **Core plumbing (Phase A).**
   - `Core` gets `cache_dir: PathBuf`: `app_cache_dir` in state.rs, a tempdir in `tests/common`.
   - `EventSink` gets `changes_updated(&ChangesUpdated{projectId, state})`, with the event name `changes-updated`, implemented in `TauriSink` and the test `Collector`.
   - `ProjectRt` gets the changes state fields.
8. **Internal dbt calls write nothing into the project.** Allowed internal flags add `--log-path <cache>/logs/<project>`, because dbt otherwise writes `logs/dbt.log` into the project. The ls calls also pass `--output-keys unique_id resource_type name original_file_path version` (space separated, see Rulings) to keep rows small.
9. **Recompute only while someone is looking.**
   - On a manifest reload, mark the set stale and emit.
   - Recompute only while the Changes page is mounted: the page calls `get_changes` on mount and on a stale event. It is debounced through the `score_gen` generation pattern (core.rs:574) and single-flight per project.
   - `get_changes` returns the current `ChangesState` at once and computes in a spawned task.
10. **Health finish hook.**
    - `RunHandle` gains `kind: Option<HealthKind>`, and `finish` calls the health parser before `flush(h, true)`.
    - `HealthState` gains `running?: {kind, runId, startedAt}`.
    - `DriftPayload` gains `stale: bool`, and drift rows gain `path` for the folder filter.
11. **Locations import.**
    - Use the parquet row API, as `artifacts/parquet.rs` does. dbt writes `cli_args` as `LIST<UTF8>` (`Field::ListInternal`) and `ingested_at` as `TIMESTAMP_MICROS` UTC.
    - An invocation without results stays unmarked until its results arrive. A results file without its invocation is likewise not marked.
    - Unreadable files are never marked as seen.
    - A per-project scan mutex.
    - walkdir runs in `spawn_blocking`.
    - The open hook is the first `index()` load (core.rs:705).
    - The 5 s target is for local disk only.
    - `NodeHistoryEntry` and `RunSummary` gain `source`; `RunSummary` also gains `gitSha?` and `gitBranch?` for imported runs.
12. **Migration.**
    - `SCHEMA` stays exactly v0. `init` runs `migrate` after it, with each step and its `user_version` bump in one transaction.
    - The store's `conn()` test helper calls `migrate`.
    - Adding `source` shifts the column positions in `get_run` (store.rs:389): update them.
13. **Base cache.**
    - Extract into `<key>.tmp`, then rename. A hit means `<key>/target/manifest.json` exists; touch the folder's mtime on a hit.
    - Read the lock with `git -C <project> show <sha>:./package-lock.yml`. "The head's lock" is the working-tree file.
    - `archive` uses `std::process::Command` in `spawn_blocking`, drains stderr, and checks the exit status after unpacking. Test that no `pax_global_header` file is created.
    - The profiles dir is `profiles::profiles_path(..).parent()`.
14. **Stronger Task 6 test.** The fake `ls` writes a `manifest.json` into the `--target-path` it receives. With defer on and a Production base, `calls.txt` contains `--defer --favor-state`. With a git base, it contains no `--defer`.
15. **Task 13's hash check** covers the whole project folder (except the fake harness's `calls.txt`) plus `.git`.

### Frontend

16. **Health glyphs.** `HealthResult.status` is `'success'|'warn'|'error'|'none'`. `none` renders with the `skipped` glyph plus text ("not run" or "not configured"), so every line has a glyph.
17. **Changes error contract.** `ChangesState` gains:
    - `errorKind: 'notGit'|'noCommits'|'shallow'|'onDefaultBranch'|'noProdManifest'|'offline'|'dbt'`;
    - `dbtOutput?`;
    - `availableKinds: ChangeBaseKind[]`.

    Task 9 renders each kind:
    - `onDefaultBranch`: an empty state with the spec text and a "Use Uncommitted (1)" button;
    - `notGit`: git segments disabled, with a title explaining why;
    - `noProdManifest`: points to the defer folder setting in the command bar;
    - `dbt`: the error, with the output in a `<details>`.
18. **Mock scenarios.** Following the existing `localStorage 'loupe.mock.*'` pattern:
    - `loupe.mock.changes` = `waiting|computing|error|empty|defaultBranch|notGit|prodOld|large`, where `prodOld` is a 30 h manifest with `includesMergedNote`, and `large` is 312 impacted nodes;
    - `loupe.mock.health` = `never|running|connectionError|freshnessConfigured|driftStale`, where `connectionError` has a `logTail` and `freshnessConfigured` has rows in all four statuses;
    - `loupe.mock.locations` = `none|missing|scanError|syncing`.
19. **Help popover** on the Changes page. It lists the D3 differences (gitignored files show as new, LFS pointers, submodules, `export-ignore`), the D4 omissions (unit tests, semantic models, metrics, functions) and the `DBT_DEFER`/`DBT_STATE` note.
20. **Keys.**
    - All page handlers copy the runs page guard (`isTypingTarget`, meta or ctrl, `app.paletteOpen`).
    - On Changes, `r` refreshes and `c` copies the selector.
    - On Health, ArrowUp and ArrowDown move focus over the status lines, Enter jumps to the section, and `r` runs only the focused section. Nothing runs on page load.
    - For more than 50 nodes, a second `B` or click within 3 s confirms; Escape cancels.
    - `<kbd>` hints sit next to the buttons, as on the runs page.
21. **Show in lineage** opens `nodeHref(firstRoot, 'lineage')` with `?roots=`. The other roots show as links in a `LineageNotice` line.
22. **Reuse existing components.**
    - The base control and the filter chips are `.seg` buttons (single select, a second click clears), not `.chip` spans.
    - The impact list uses `ResultTable`'s windowing.
    - The palette gets an `action` row kind: "Build impacted" (disabled unless the set is ready). "Changes" and "Health" are `nav` rows, and "Run health check" navigates to Health.
23. **Imported runs in the UI.**
    - The location badge is the existing `.chip`, in the runs table's empty defer column.
    - The source filter is a second `.seg`, shown only when a location exists.
    - "Last sync" time sits next to Sync.
    - The popover shows "not found, skipped" and the path for missing folders.
    - Run detail for an imported run:
      - hide the Log tab, and put "Imported from <name>, no log available" in the header meta;
      - hide Rerun and make `R` do nothing;
      - timeline deltas compare only against the same source.
    - The project home Recent runs and the RunDrawer history include imported runs with the badge. The RunPill stays local only. The model page duration sparkline uses local runs only.
24. **Verify** includes a screenshot at 880 px window width: four tabs, crumbs, Search and the pill must fit.

## Plan sequence

Tasks 1 and 2 set the contract (Phase A, ruling 1). Then the backend tasks 3 to 8 and the frontend tasks 9 to 12 run in parallel (Phase B). Task 13 comes last (Phase C).

### Task 1: Store migration and new tables

**Files:** modify `src-tauri/src/store.rs`.
**Interfaces:**
- A `migrate(&Connection)` that reads `PRAGMA user_version` and applies numbered steps. Version 0 is the current schema; step 1 brings it to version 1.
- Step 1 adds:
  - `projects.change_base TEXT`;
  - `runs.source TEXT NOT NULL DEFAULT 'local'`;
  - `runs.external_id TEXT`;
  - `runs.git_branch TEXT` (imported runs; their sha goes in the existing `git_commit`);
  - a unique index on `runs(project_id, source, external_id)` where `external_id IS NOT NULL`;
  - the tables `health_checks (project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE, kind TEXT NOT NULL, ran_at TEXT NOT NULL, status TEXT NOT NULL, payload_json TEXT NOT NULL, UNIQUE(project_id, kind))`, `artifact_locations (project_id ... CASCADE, name TEXT NOT NULL, path TEXT NOT NULL, last_scan_at TEXT, last_scan_json TEXT, UNIQUE(project_id, name))` and `location_files (project_id ... CASCADE, path TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, PRIMARY KEY(project_id, path))`.
- Store functions:
  - `get_change_base`, `set_change_base`;
  - `upsert_health`, `get_health`;
  - `list_locations`, `add_location`, `remove_location`, `set_location_scan`;
  - `seen_file`, `mark_file`;
  - `insert_external_run(&ExternalRun, node results) -> bool` (false if it already exists);
  - `successful_nodes(project) -> uniqueId -> newest completed_at` of local `success`/`pass` results (notBuilt and drift staleness);
  - `latest_local_run(project)`;
  - `list_runs` and `node_history` gain `source` in their rows; `RunSummary` gains `gitSha`/`gitBranch` (imported runs only).

**Tests:**
- migrating a version-0 database built from the old `SCHEMA` keeps its existing rows and reaches version 1;
- migrate is idempotent;
- `upsert_health` replaces;
- inserting the same external run twice gives false the second time;
- deleting a project cascades.

**Verify:** `cargo test store`.

### Task 2: Contract (DTOs, api.ts, mocks)

**Files:** modify `src-tauri/src/types.rs`, `src-tauri/src/commands.rs` (stubs returning `Err("not implemented")` are fine until the backend tasks land), `src-tauri/src/lib.rs` (register the commands), `src/lib/api.ts`, `src/lib/mock.ts`.
**Interfaces (camelCase over IPC):**
- `ChangeBaseKind = 'uncommitted' | 'branch' | 'production'`.
- `ChangeSet`:
  - `{ base: {kind, label, sha?, defaultBranch?, commitsAhead?, uncommittedFiles?, manifestPath?, manifestAge?, includesMergedNote: bool}, roots: ChangeNode[], impact: ImpactNode[], exposures: string[], files: ChangedFile[], unmappedFiles: ChangedFile[], computedAt, manifestAt, command: {changed: string, impacted: string, deferred: bool} }`;
  - `ChangeNode {uniqueId, name, resourceType, change: 'added'|'modified'|'deleted'|'renamed'|'disabled', path?, renamedFrom?, latestStatus?}`;
  - `ImpactNode {uniqueId, name, resourceType, materialization?, depth, via: string[], testCount, latestStatus?, flags: ('failing'|'incremental'|'untested'|'exposure'|'notBuilt')[]}`;
  - `ChangedFile {status: 'A'|'M'|'D'|'R'|'?', path, oldPath?}`.
- `ChangesState = {state: 'idle'|'waiting'|'computing'|'ready'|'error', kind: ChangeBaseKind, availableKinds: ChangeBaseKind[], waitingFor?: string, error?: string, errorKind?, dbtOutput?, stale: bool, set?: ChangeSet}` (`kind` is the selected base; `stale` is ruling 9's "marked stale").
- Optional fields are `T | null` in api.ts and `Option<T>` (serialized as null) in Rust, as everywhere else in the contract.
- `HealthState`:
  - `{ connection?: HealthResult<ConnectionPayload>, freshness?: HealthResult<FreshnessPayload>, drift?: HealthResult<DriftPayload>, freshnessConfigured: number, sourceCount: number, topSources: {uniqueId, name, downstream}[], running?: {kind, runId, startedAt?} }`;
  - `HealthResult<P> {kind, ranAt, status: 'success'|'warn'|'error'|'none', summary, payload: P}`.
  - The payload per kind is typed:
    - `ConnectionPayload {target, adapter, message, logTail?}`;
    - `FreshnessPayload {rows: {uniqueId, name, status, maxLoadedAt?, ageSecs?, warnAfter?, errorAfter?}[], unconfigured: number}` (`warnAfter` and `errorAfter` in seconds);
    - `DriftPayload {catalogAt, stale, rows: {uniqueId, name, path?, kind: 'missingInWarehouse'|'typeDiffers'|'notBuilt'|'undocumented', column?, yamlType?, warehouseType?}[]}`.
- `ArtifactLocation {name, path, exists, lastScanAt?, lastScan?: ScanReport}`, `ScanReport {imported, skippedFiles, firstError?}`.
- `RunSummary` gains `source: string`, `gitSha?`, `gitBranch?`; `NodeHistoryEntry` gains `source`.
- Commands:
  - `get_changes(projectId, refresh: bool)`;
  - `set_change_base(projectId, kind)`;
  - `build_changes(projectId, which: 'changed'|'impacted') -> RunId`;
  - `run_health_check(projectId, kind: 'connection'|'freshness'|'drift'|'catalog') -> RunId | null`;
  - `get_health(projectId)`;
  - `list_locations`, `add_location(projectId, name, path)` and `remove_location(projectId, name)` (both return the updated `ArtifactLocation[]`), `sync_locations(projectId) -> ScanReport`.
- Event (ruling 7): `changes-updated` carries `{projectId, state: ChangesState}` whenever it changes. Task 6's and Task 11's mentions of `changes:<id>` mean this event.
- Mocks: realistic data for a branch with 3 roots (one added), 40 impacted nodes over 4 depths, every flag present, and one unmapped file. Health has a configured connection, freshness with zero configs, and drift with 3 rows. There is one location, `prod`, with 2 imported runs.

**Tests:** `cargo check`; `npm run check`; a Vitest case that the mock ChangeSet type-checks and has every flag.
**Verify:** the gate.

### Task 3: Git helpers

**Files:** create `src-tauri/src/changes/mod.rs` and `src-tauri/src/changes/git.rs`.
**Interfaces:**
- `trait GitRunner { async fn git(&self, dir: &Path, args: &[&str]) -> Result<String, GitError>; }`, with a process implementation and a stub for tests.
- `repo_info(dir) -> RepoInfo {top, prefix, head, branch?}`.
- `default_branch(dir) -> String`:
  - `origin/HEAD` (`symbolic-ref`);
  - else `origin/main` or `origin/master` if it resolves;
  - else local `main` or `master`.
- `merge_base`.
- `changed_files(dir, base_sha) -> Vec<ChangedFile>`: `git diff --name-status --relative -z <sha>` plus untracked files from `git status --porcelain -z --untracked-files=all`, limited to the prefix.
- `commits_ahead`.
- `archive(top, sha, dest)`: pipe `git archive --format=tar <sha>` (run in the repository root `top`) into the `tar` crate, extracting into `dest`.
- User errors (spec §1.2): not a git repo, no commits, no merge base (shallow), on the default branch.

**Tests:**
- default-branch fallbacks via the stub;
- `-z` parsing of `M`, `A`, `D`, `R100 old new` and untracked entries;
- a prefix filter for a project in a subfolder;
- a real `archive` into a temp dir from a temp git repo, created by the test with `git init`.

**Verify:** `cargo test changes::git`.

### Task 4: Base manifest cache

**Files:** create `src-tauri/src/changes/base.rs`; small hooks in `core.rs`.
**Interfaces:** `ensure_base(ctx, project, sha) -> PathBuf` (the folder holding `manifest.json`). It follows changes spec D3:
- the key is `sha + target + dbt version + hash of package-lock.yml at that sha` (read with `git show <sha>:<prefix>/package-lock.yml`; missing means no packages);
- extract the archive, then work in the prefix subfolder;
- when the lock hash equals the head's, copy the head's `dbt_packages` into `<key>/dbt_packages`;
- run `dbt parse --packages-install-path <key>/dbt_packages --target-path <key>/target --profiles-dir <loupe's profiles dir>` through `capture` under the lock, with the project env;
- keep the 3 newest keys per project (mtime), delete the older ones;
- for the production kind, return the defer folder after checking that its `manifest.json` exists.

**Tests:**
- key derivation;
- pruning keeps 3;
- the copy happens only when the hashes match (pure functions over paths);
- a real parse is covered in Task 13.

**Verify:** `cargo test changes::base`.

### Task 5: Roots, classification, impact

**Files:** create `src-tauri/src/changes/compute.rs`.
**Interfaces:**
- `parse_ls_events(stdout) -> Vec<LsRow>`: the `Z052` events; `data.msg` is a JSON string with `unique_id`, `resource_type`, `name`, `original_file_path` and, if present, `version`.
- `ls_args(base_dir, target_path, kind)`: the two calls from changes spec D4.
- `classify(roots, base_manifest, current_manifest, renames) -> Vec<ChangeNode>`, per spec §1.5. Renames come from `R` entries in `changed_files`, matched on `original_file_path`.
- `impact(current_manifest, roots) -> Vec<ImpactNode>`: BFS with depth and via; tests become counts; exposures are listed. Flags:
  - `failing`: latest status from the store;
  - `incremental`: materialization;
  - `untested`: test count 0;
  - `exposure`;
  - `notBuilt`: no successful node_result in the store and not ephemeral.
- `selector(node)` per spec D6: `name`, `name.vN`, `source:src.table`, `exposure:name`.
- `build_command(roots, which, defer: Option<&Path>) -> String`.
- The manifest types here may be a slim `serde` struct reading just nodes, sources, exposures, disabled, parent_map and child_map from the `ls` target's `manifest.json`.

**Tests:**
- the `Z052` parser on a recorded line: record one from the fixture project in a scratch copy and store it under `tests/fixtures/`;
- each classification case;
- impact depth when there are two roots, one an ancestor of the other (depth is the minimum, via has both);
- selectors for each type;
- the deferred command contains `--defer --favor-state --state`, and a git base has no `--defer`.

**Verify:** `cargo test changes::compute`.

### Task 6: Changes in core and commands

**Files:** modify `src-tauri/src/core.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/dbt/runner.rs` (`final_args` gets an explicit override, `DeferMode::{Auto, Off, On(PathBuf)}`, and every existing caller passes `Auto`).
**Interfaces:**
- **`get_changes(refresh)`:**
  - Returns the cached set unless `refresh` is set or the cache's base key or manifest time is stale.
  - Otherwise it computes: repo_info, then base, then `ensure_base`, then the two `ls` calls via `capture` with `--target-path <app cache>/ls/<project>`, then classify and impact.
  - While computing it emits `changes:<id>`: `waiting` (with the active run's label) while the lock is held by another run, then `computing`, then `ready` or `error`.
- **Recompute:** after a manifest reload, but only when a ChangeSet exists in memory for the project, and debounced 2 s.
- **`build_changes(which)`:** builds the command from the cached set and starts a normal run with `DeferMode::Off` for git bases, and for Production `On(folder)` if `defer_enabled`, else `Off`. It refuses when the cached set is not `ready`.
- **`set_change_base`:** stores the base and triggers a recompute.

**Tests:**
- `final_args` with `Off` never adds defer, even when the project has defer on;
- `Auto` behaves as before;
- core: `build_changes` refuses without a ready set. This uses the existing `fake_dbt` test harness: extend it so it answers `ls` with recorded `Z052` lines.

**Verify:** `cargo test`.

### Task 7: Health

**Files:** create `src-tauri/src/health/{mod.rs,freshness.rs,drift.rs,connection.rs}`; modify `core.rs` and `commands.rs`.
**Interfaces:**
- `run_health_check(kind)` starts a normal run:
  - connection: `debug --connection`;
  - freshness: `source freshness`;
  - catalog: `docs generate --write-catalog`;
  - drift: needs no dbt run; it computes from the artifacts and returns `null`.
- When a run finishes, its kind's parser runs and `upsert_health` stores the result. For catalog, drift is recomputed afterwards.
- `get_health` returns the stored results plus `freshnessConfigured`, `sourceCount` and `topSources` computed from the manifest: sources with `freshness.warn_after` or `freshness.error_after` set, or a `loaded_at_field`, count as configured. The top 10 sources rank by downstream model count.
- `freshness.rs`: parse `target/sources.json`; fall back to log events if it is missing. Rows are sorted by `ageSecs / errorAfterSecs`, descending.
- `drift.rs`:
  - raw manifest `columns` (not the index) against `catalog.json` nodes and sources, case-insensitive;
  - the kinds from changes spec §3.4;
  - ephemeral models are excluded from `notBuilt`;
  - type normalisation: lower case, drop `(...)`, then map `text|string|varchar|char|character varying -> varchar`, `number|numeric|decimal|int|integer|bigint|smallint -> number`, `timestamp_ntz|timestamp without time zone|datetime -> timestamp_ntz`, `float|double|real|float8 -> float`, `boolean|bool -> boolean`.
- Connection status: ok when the exit code is 0, else error; the summary is the target and adapter.
- Out-of-date rule (changes spec D7): `drift.stale = some reported node has a successful node_result completed after catalog generated_at`.

**Tests:**
- a freshness parser fixture: write a small `sources.json` by hand in the shape dbt documents, then check its fields against the reference project's real `target/sources.json` (read-only);
- drift on a hand-made manifest and catalog pair, covering each kind, the normalisation table and ephemeral exclusion;
- the configured-source count;
- the top-sources ranking.

**Verify:** `cargo test health`.

### Task 8: Artifact locations

**Files:** create `src-tauri/src/locations/{mod.rs,scan.rs}`; modify `core.rs`, `commands.rs`, `Cargo.toml` (`walkdir`).
**Interfaces:**
- `scan(project, location) -> ScanReport {imported, skippedFiles, firstError?}`, per locations spec §2:
  - Walk the folder, find `run/invocations/*.parquet` and `run/results/*.parquet`, and skip files already in `location_files` with the same size and mtime.
  - Read new files with the `parquet` crate's arrow reader.
  - Import invocations whose command is build, run, test, seed or snapshot, with results grouped by `invocation_id`. Results whose invocation hasn't been seen are held until a later scan (keep them by not marking their file as seen).
  - Node timings come from the `timing` JSON (`execute`, else `compile`).
- `sync_locations(project)` scans every location sequentially. It is called on project open (in a spawned task, never failing the open) and by the command.
- `add_location` validates the name (`^[a-z0-9-]{1,24}$`) and checks that the path exists.

**Tests:**
- Fixture parquet written by the test with arrow (same schema as dbt 2.0.18, see the locations spec D2): nested pod folders, two invocations, one `parse` invocation that must be skipped, a corrupt file that is counted and skipped, and a results file before its invocation file (imported on the second scan).
- A second scan imports 0.
- Timing extraction.

**Verify:**
- `cargo test locations`;
- a manual check: scan `/tmp/loupe-fixtures/fxm` (real dbt 2.0.18 output from building the fixture twice) imports 2 runs.

### Task 9: Changes page (frontend)

**Files:** create `src/routes/project/[id]/changes/+page.svelte` and `src/lib/components/changes/*`; modify `src/lib/api.ts` (`changesHref`), `src/lib/components/shell/TopBar.svelte` (Changes and Health tabs after Runs and SQL).
**Behaviour:** changes spec §2.
- The segmented base control with keys 1, 2 and 3, and the muted base line.
- Chips with counts that filter the list.
- The Changed section, then deleted, renamed and disabled rows, then the collapsed "n changed files dbt doesn't count".
- Impact grouped by depth: depth 1 open, deeper groups collapsed with a summary; rows sorted failing, incremental, untested, name; a via column; virtualised for over 200 rows.
- Actions `b`, `B`, Copy selector and `l` (Show in lineage, which opens lineage on the first root with the others listed).
- The exact command in mono under the buttons. With a git base, the no-defer line sits next to the buttons.
- Confirm on the second click above 50 nodes.
- States: waiting (the "Waiting for the current run (...) to finish" text), computing (old list dimmed, buttons disabled), error (with dbt output, in a details element), and empty (no changes, or on the default branch).
- The right-click node menu on rows (reuse `nodeMenu`).
- Pure logic goes in `src/lib/changes.ts`: grouping, sorting, chip filtering and the confirm threshold.

**Tests:** Vitest on `changes.ts`. Check visually in the browser with mocks.
**Verify:** the gate, plus screenshots in light and dark.

### Task 10: Health page (frontend)

**Files:** create `src/routes/project/[id]/health/+page.svelte` and `src/lib/components/health/*`.
**Behaviour:** changes spec §3.
- The status lines first (StatusGlyph plus text plus age), then a section per check with Run and `r` for the focused section.
- While running, the previous result stays visible under "Running (m:ss), showing results from ...", with Cancel.
- The note that a running check blocks builds.
- Freshness with zero configured sources: Run disabled with the spec text, a copyable YAML snippet, and the top-10 sources list with links.
- Drift: grouped by model, kind filter chips, undocumented off by default, the catalog age, and Refresh catalog.
- Model page chips only for `missingInWarehouse`, `typeDiffers` and freshness warn or error (modify the model page header component).

**Tests:** Vitest for the drift grouping and filter logic in `src/lib/health.ts`.
**Verify:** the gate, plus screenshots.

### Task 11: Change badges and entry points

**Files:** create `src/lib/components/ChangeBadge.svelte`; modify the tree, the search palette, `LineageNode.svelte`, the model page header and the project home.
**Behaviour:**
- The D8 badge (`A`, `M`, `D`, `R`, `Off`), 14px, bordered mono, with a tooltip saying what it is compared against. It shows only while a ChangeSet is loaded: a small store that subscribes to `changes:<id>` and the cached `get_changes(refresh=false)`.
- Palette entries "Changes", "Health", "Build impacted" and "Run health check".
- The project home line "branch: n changed, m downstream [Open]", only when a set is in memory.

**Tests:** Vitest for the badge text and tooltip mapping.
**Verify:** the gate, plus screenshots of the tree and lineage with badges.

### Task 12: Runs from locations (frontend)

**Files:** modify `src/routes/project/[id]/runs/+page.svelte`, the run detail page and the model page's recent runs; create `src/lib/components/runs/LocationsPopover.svelte`.
**Behaviour:** locations spec §4.
- A source filter (all, local, each location).
- A bordered location badge on imported runs.
- The Locations popover: add with the folder picker and a name, remove, last scan, first error.
- A Sync button with a spinner.
- Run detail for imported runs: "Imported from <name>, no log available" in place of the log tab.

**Tests:** Vitest for the source filter.
**Verify:** the gate, plus screenshots.

### Task 13: Integration, verification, release

**Files:** create `src-tauri/tests/changes_git.rs` (real dbt-oss against the DuckDB fixture, following `real_dbt.rs` and its skip conditions).
**Tests (spec §5.2):** a temp git repo holding a copy of the fixture project.
- An edited model is found with *Uncommitted*, and its child shows in impact.
- Added, deleted, disabled and renamed models.
- A comment-only edit is an unmapped file.
- The project in a repo subfolder.
- A gitignored `profiles.yml` in the project.
- A package-lock difference.
- The project's `target/`, `dbt_packages/` and `.git` are byte for byte unchanged afterwards (hash the trees before and after).
- `build_changes` with a git base and defer on carries no `--defer`.

**Manual verification, read-only on the reference project:**
- In a scratch copy of the reference project on a branch with one edited model, compute Branch and check the roots against `dbt ls --select state:modified` by hand.
- Run the locations scan against the scratch `fxm` folder.
- Do not run Health against the reference project: the user does that.

**Release:**
- `npm run tauri build -- --bundles app`;
- close a running loupe, then copy to `/Applications/loupe.app` (`ditto`) and relaunch;
- check that the app starts and that the Changes and Health tabs render on the reference project.

**Verify:** all tests green and the app relaunched.

## Rulings

Implementers add a dated line here when a task turns out wrong, and fix the task text too.

- 2026-12-11 (Phase A, Task 1): `list_runs` sorts `COALESCE(started_at,'9999')`, not `''`, which would have sent queued runs to the bottom. Migration step 1 also adds `runs.git_branch` (ruling 11's `gitBranch` needs storage). Store gained `successful_nodes` and `latest_local_run` so the ruling 4 filters live in one place. `node_history` sorts by completed time, so imported results slot in by date.
- 2026-12-11 (Phase A, Task 2): the event is `changes-updated` with `{projectId, state}` (ruling 7 wins over Task 2's `changes:<id>`), and `HealthResult.status` uses `success` (ruling 16). `ChangesState` gained `kind` (the selected base, so the segmented control works before any set exists, e.g. in error states) and `stale` (ruling 9 needs the "marked stale" to be visible). `add_location`/`remove_location` return the updated list; `sync_locations` returns `ScanReport` (the same type as `lastScan`). `HealthResult` is generic over its payload. `healthHref(pid, section?)` takes an optional section anchor (`#connection`, `#freshness`, `#drift`) for the model page chip and the Enter key. The cache dir is not created up front: each user does `create_dir_all` on its own subfolder.
- 2026-12-11 (Phase B, Tasks 9 to 12, frontend): the badge store (`src/lib/stores/changes.svelte.ts`) only listens to `changes-updated` and to what the Changes page's own `get_changes` returns; it never calls `get_changes` itself, so a backend that computes on a cache miss can't be started from the tree or home (spec §2.6 wins over Task 11's "cached get_changes"). `ChangeBase` has no branch name, so the home line reads "Branch: 3 changed, 40 downstream" (the base kind) instead of "feature/x: ...". "Build n impacted" counts `impact.length`, as in spec §2.5. Copy selector copies the impacted selector (roots with `+`). `ChangeBadge` was created in Task 9, since the Changes page needs it. The model page gets its health chips by calling `get_health` (stored results only, runs nothing).
- 2026-12-11 (Phase B backend, Task 3): `git archive` run from a subfolder archives only that subfolder, so `archive` takes the repository root (`RepoInfo.top`); the base parse then works in the prefix below the extracted tree. "No default branch found" reports as `errorKind: shallow` (no merge base) with its own message. A failed git call that is not a user error reports as `errorKind: dbt` with git's stderr in `error`.
- 2026-12-11 (Phase B backend, Task 5): checked on dbt 2.0.18. `--output-keys a,b` matches no key and prints every row as `{}`; the keys must be separate values (`--output-keys unique_id resource_type ...`). The first ls call selects types with `--resource-type model seed source exposure` (multi-value, no `--exclude`). `state:modified` also lists tests, which classification drops. *via* lists every root a node is reachable from, at any depth (spec §1.6 and the Task 5 test); the `ImpactNode.via` doc comment's "at that depth" is wrong. `build_command` includes the defer flags for display only; the run itself gets them from `start_run_with(DeferMode::On)` (ruling 6). A changed file is *unmapped* when it is neither a root's `original_file_path` (or rename source) nor the YAML in its `patch_path`.
- 2026-12-11 (Phase B backend, Task 6): every `get_changes` call (refresh or not) schedules a check; the check resolves the base key with cheap git calls and reuses the set when the key and the project manifest's (mtime, size) are unchanged, so only `refresh` or a real change runs dbt. The 2 s debounce applies only when the state is `stale` (after a save); a mount computes at once. Because `get_changes` starts work when nothing is cached, the badge store and the project home line (Task 11) must not call it: they keep the last `changes-updated` payload per project in an app-wide store. `waitingFor` falls back to "dbt parse" when the lock is held by an internal call rather than a run. The production base line is "vs <folder>/manifest.json, includes changes merged since you branched"; `manifestAge` carries the age.
- 2026-12-11 (Phase B backend, checked against real dbt 2.0.18 for Task 13): (a) a comment-only edit to a model's SQL *is* `state:modified` in dbt 2.0.18, so Task 13's "comment-only edit is an unmapped file" must use a file dbt doesn't read (e.g. a README or a `.md` under models/ without docs blocks). (b) Any dbt 2.0.18 command run in a project appends `dbt_internal_packages/` to its `.gitignore` once, and writes `.user.yml` into the profiles dir unless `DBT_SEND_ANONYMOUS_USAGE_STATS=false`. loupe's own `drain_parse` already does the same, so Task 13's byte-for-byte check should run one dbt command (or loupe's parse) in the fixture before taking the "before" hashes.
- 2026-12-11 (Phase B backend, Task 7): a stored result's `payload_json` is `{"summary", "payload"}` (the store has no summary column; the schema is unchanged). Freshness config is read from the source's top level and from `config` (v2 writes it under `config`, `count: null` means unset). `dbt source freshness` exits 1 when a source is stale, so the parser ignores the exit code and uses `sources.json` when its `invocation_id` matches the run (else the `Freshness of x.y: status` log lines); only no rows plus a non-zero exit stores an error. Freshness status: error for `error` or `runtime error`, warn for `warn`, `none` when nothing was checked. Drift compares only the root project's nodes (packages excluded), and is `warn` only for missing columns or type differences; not built and undocumented are informational. Drift without catalog.json stores status `none` ("no catalog yet"). Connection target comes from dbt's `Debugging profile: <target>` line. Topsources rank by distinct downstream models at any depth.
- 2026-12-11 (Phase B backend, Task 8): the parquet fixture writer lives in `locations::scan::fixture` (cfg(test)), so the scan scenario test is a lib test in `core/locations.rs` rather than under `tests/`. `store::has_external_run` was added so a file whose invocation was imported earlier can still be marked. An imported run's `command` is dbt's command plus `--select <selector>` (no `cli_args`, which carry local paths); its status is `success` only when the invocation succeeded and no node failed. Node names come from the current index, else the id's last segment. A missing folder is skipped without touching its last scan. `add_location` does not scan: the UI calls `sync_locations` after adding. The name `local` is refused. Manual check: the scratch `fxm` folder (dbt 2.0.18, fixture built twice) imports 2 runs with 10 results each in 7 ms; a second scan imports 0.
