# Review Follow-ups Implementation Plan

**Goal:** everything the 2026-12-13 review found, built and reviewed. Failures should lead to their cause, the colours should mean one thing each, and the workflow should stop blocking. Navigation, the model page and runs each get their fixes, plus two new Changes features: the My dev base and Compare with prod.

**Architecture:**
- The work runs in eight waves. Each wave is one builder agent with its own file ownership, and two waves may run in parallel when their files are disjoint.
- Backend changes stay in pure, tested Rust modules with thin glue in `core/*.rs`.
- Frontend work is mock-first, so every screen can be reviewed in the vite dev server on port 5199.

**Tech Stack:** Rust (tokio, rusqlite, serde, parquet), Tauri 2 plugins (notification, window-state, single-instance), Svelte 5 runes, Vitest, CodeMirror 6.

**Spec:**
- `docs/superpowers/specs/2026-12-13-loupe-compare-and-my-dev-design.md`, all of it (Waves 7 and 8);
- the review page `docs/superpowers/reviews/2026-12-13-review.html` (findings arrays at the bottom, with file references) for everything else.

## Global Constraints

- **User-facing text:**
  - no em-dashes, emoji, or interpuncts as separators;
  - no gradients;
  - no coloured left-edge bar for selection;
  - status is never shown by colour alone (always a glyph or a word too).
- **Never write into the project folder, `dbt_packages/` or `.git`.** Internal dbt calls write below the app cache dir.
- **The reference project** is read-only:
  - `dbt parse` and `dbt ls` only, and only in a scratch copy under `/tmp/loupe-fixtures/`;
  - never build, run, test, show, docs, freshness or debug against it (real Snowflake).

  The DuckDB fixture `src-tauri/tests/fixture_project` may be run freely in a scratch copy.
- **Edits:**
  - edit files with the Edit and Write tools, never shell redirection;
  - use `rg` and `fd`, not `grep` and `find`;
  - no new branches or worktrees.
- **Mocks:** every new command gets a mock in `src/lib/mock.ts` with data that exercises the new UI (errors, warnings, a stale result, a failing test).
- **Gate:** run before handing a wave back.
  - `cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings`
  - `npm test && npm run check`

  `cargo fmt --check` may flag `build.rs` and `dbt/log.rs`, which predates this work. When two waves run in parallel, a gate failure in the other wave's files is not yours: report it and don't touch it.
- **Commits:**
  - the orchestrator commits, not the builder agents;
  - one conventional commit per wave (or per task when a wave is large);
  - `git -c commit.gpgsign=false commit`;
  - no `Co-Authored-By`.

## Rulings

1. **Error colour.** Light `#c93a32`, dark `#f26d64`. Resource-type glyphs use `--muted` everywhere except the lineage graph and its legend, where type colours stay. Move `--cat-8` (unit test) off brown, to a blue-grey such as `#5b6b8c` light and `#8fa0c4` dark.
2. **Fonts.** Bundle IBM Plex Sans (400, 500, 600) and IBM Plex Mono (400, 500) through `@fontsource/ibm-plex-sans` and `@fontsource/ibm-plex-mono`, imported in the root layout. The app is offline, so no Google Fonts.
3. **Status kinds.** Add `stale` (amber, clock glyph), `skipped` (slashed circle) and `never` (dashed ring). "Not configured" states are plain muted text, with no glyph.
4. **Run deep link.** `runs/{id}?tab=results|timeline|log&node=<unique_id>`. The run page reads and writes both parameters with `replaceState`, so back/forward and deep links work. The helper is `runResultHref(pid, runId, uid?)` in `paths.ts`, and every mention of a failure uses it.
5. **Retry.**
   - "Retry failed" runs `dbt retry`.
   - "Rebuild failed and downstream" runs `build -s result:error+ result:fail+ --state <that run's target copy>`. If loupe has no state copy for the run, the button is hidden. It is never shown disabled.
6. **SQL outside the lock.**
   - `show` runs with its own `--target-path` under the app cache (`<cache>/projects/<id>/show-target`), not under the dbt lock.
   - Two shows at once are fine. A new show for the same editor cancels the previous one.
   - Cancel kills the process group, as runs do.
7. **Notifications.** `tauri-plugin-notification`, with permission requested on first use. A notification shows when a run finishes while the window is unfocused; clicking it focuses the window and opens the run. A failed run sets a dock badge, cleared on focus.
8. **Window.** Add `tauri-plugin-window-state` and `tauri-plugin-single-instance`, and an app menu that mirrors the key bindings (Run, Rerun, Cancel, Changes bases, Search, Shortcuts).
9. **Search.** The index adds macros, tests and unit tests to search. Runs are matched by command text and by `#<id>`. An empty query shows the last 8 visited pages (localStorage), then commands with their shortcuts.
10. **Shortcuts overlay.** `?` opens a sheet listing every binding from `keys.ts`. That list is the single source of truth, and the menu and palette read it too.
11. **Model config.** `config` renders for every resource, keeping only user-set keys from `unrendered_config`. Header chips show contract (enforced or not), access, version and latest_version, and the group owner. Remove `contract` and `access` from `DEFAULT_NOISE`.
12. **Insights.** A new route `project/[id]/runs/insights`. It works over stored `node_results` and defaults to the source "prod" when any location exists, else "local".
    - Per node: median duration over 14 days, the change against the previous 14 days, fail rate, and flakiness. Flakiness is the number of status flips between pass and fail over the last 20 results.
    - Sorts: got slower, flaky, failing.
13. **Logs.**
    - Parsed log lines are stored per run: level, node unique_id, event code, message, timestamp.
    - The log view filters by level and node, and searches.
    - Clicking a timeline bar or result row scopes the log to that node.
14. **Production target folders** (from the gitops proposal). The location scanner also reads `**/target/*/` folders under a location:
    - `sources.json` becomes freshness history with source "prod";
    - `dbt.log` (JSON lines) becomes the imported run's log and diagnostics;
    - `query_log.sql` gives query ids per node.

    Each folder joins its run through `invocation_id` (in `run_results.json` `metadata.invocation_id` and in each log line). Folders with no matching run are still read for freshness.
15. **Query cost.** Store `query_id`, `rows_affected` and `bytes` when available. There is no Snowflake account URL in config, so no profile link: the query id has a copy button.
16. **Selector lineage.** A new top-level tab "Lineage" (`project/[id]/lineage?select=...`). The selector is resolved with the existing internal `dbt ls` capture, and the graph renders with no focus node. Above 300 nodes, show a notice and render types only.
17. **Code links.** In the Code tab's source view, `ref('x')`, `source('a','b')` and macro calls become links: Cmd-click or plain click on an underlined token, through a CodeMirror decoration.

### Rulings added during Waves 1 and 2 (2026-12-13)

18. **Retry failed** is one button next to Rerun, not one per Failures row, because `dbt retry` retries every failure at once. It shows only on the newest local errored run.
19. **Per-run state copies.** After each local run, loupe keeps that run's `manifest.json` and `run_results.json` in `<cache>/projects/<id>/runs/<run_id>/state/`, for the last 20 runs. "Rebuild failed and downstream" uses that copy.
20. **Run page URL writes** use `goto(url, { replace: true, reset: false })`, not `replaceState`. This keeps scroll and focus; on this SvelteKit version shallow routing doesn't update `page.url`, and `GotoOptions` has no `noScroll` or `keepFocus`.
21. **Duration deltas** under 10% are hidden as noise.
22. **One-line errors** strip dbt's boilerplate prefixes and show the first meaningful line. A generic test message ("Error") is replaced by "N failing rows".
23. **Defer on Changes builds** is available on every base (`--defer --favor-state --state <prod>`), but its default follows the project's defer toggle: on only when that toggle is on and a production manifest is set. The palette and the page use the same rule, and the page checkbox overrides it per build. Compile defers like show, so the Compiled view matches what Run sends.
24. **Copy selector** stays names only; `state:modified+` gets its own copy button next to it. Two buttons read clearer than one that copies two things.
25. **Compare default** is the newest prod run sharing at least half of this run's nodes; with no such prod run, the newest other-source run that does; otherwise none is picked. The picker says why its default was chosen.
27. **Compare counts are honest.** Sampled keyed counts are shown as sample counts ("in a 10% sample") with an estimate marked "about"; rows with a NULL key are counted apart and left out of the join; duplicate keys on either side are counted, and when any exist the keyed counts are withheld with the reason and the panel falls back to the profile view. A user can ignore columns per model (volatile load timestamps) and rerun; ignored columns are stored and named in the summary.
26. **Stored logs** are kept for the newest 50 runs per project (5000 lines per run); older runs' lines are pruned on insert.

## Waves

The parallel pairs are 1 with 2 and 3 with 4. Waves 5 and 6 run in parallel too, but 6 also owns `runs/[runId]`. Waves 7 and 8 run after the others, in sequence.

### Wave 1: Failures lead to their cause

**Owns:**
- `src/routes/project/[id]/runs/**`;
- `src/lib/components/runs/ResultsTable.svelte`;
- `ModelHeader.svelte`;
- the Tests block of `OverviewTab.svelte`;
- the Needs attention block of `src/routes/project/[id]/+page.svelte`;
- `paths.ts`;
- the backend run-result and test plumbing.

**Tasks:**
1. **Messages and failure counts on the model.**
   - `NodeStatus` and `TestInfo` get `message` and `failures`.
   - `TestInfo` also gets `compiled_sql` (when available), `last_run_id` and the column it tests.
   - The model header shows the first error line under the status, linked with `runResultHref`.
   - Test rows expand to show the message, the failure count, the compiled SQL and a link to the run.
   - "Query failing rows" opens the SQL page seeded with the compiled test SQL.
   - Tests count text uses the error colour plus a glyph when any test fails.
2. **Run page state in the URL** (ruling 4). Add the helper, and make the overview's Needs attention rows and the model's Recent runs rows link to the failing result.
3. **Failures first.**
   - An errored or warned run opens with a Failures block above the tabs: one row per failed or warned node with its name and first 3 message lines.
   - Each row shows "skipped N downstream", computed from the DAG over the run's skipped nodes.
   - Each row has actions: Open model, Show log lines (log tab scoped to the node), and Retry failed (ruling 5).
   - Imported runs get "Reproduce locally": `build -s <node> --defer --state <defer folder>`, shown only when a defer folder exists.
4. **Run list.**
   - The Results column names the first failing node.
   - Duration shows a delta against the median of the last 10 runs of the same command and source, as a coloured word ("+40%") with its sign.

**Tests:**
- Rust: message and failures flow from run results into `NodeStatus` and `TestInfo`; skipped-downstream counting.
- Vitest: `runResultHref` and its parsing round trip; the median delta.

### Wave 2: Visual system

**Owns:**
- `src/app.css`;
- `src/lib/status.ts`;
- `src/lib/components/common/{StatusGlyph,TypeGlyph,Sparkline}.svelte`, plus a new `common/EmptyState.svelte` and `common/Skeleton.svelte`;
- the tiles section of `src/routes/project/[id]/+page.svelte` (not Needs attention);
- `package.json` for the fonts;
- the root layout's font import.

**Tasks:**
1. Rulings 1 and 2: colour tokens and bundled fonts.
2. Ruling 3: the new status kinds, used by the places that currently fake them. `CodeTab.svelte:25` and `DriftSection.svelte:26` draw stale with the warn glyph; change them to the new `stale` kind.
3. **Chips, keycaps, tags and rules.**
   - `kbd` gets a surface fill and a 2px bottom border.
   - Tags become fill-only (`--raised`, no border).
   - Git letters (M, A, R, D) become coloured mono text without a box: A ok, D err, M warn, R accent.
   - The "prod" chip is the one loud chip: accent fill, white text.
   - Add `--border-subtle` for row dividers and use it in list and table rows; keep `--border` for structure.
4. **Type scale.** Add `--fs-11`, `--fs-12`, `--fs-13`, `--fs-15`, `--fs-18` and replace ad hoc sizes in components. Selected rows keep their fill but drop weight 600.
5. **Home tiles.** Replace the count tiles with one neutral stats line. Needs attention and Recent runs move to the top of the page.
6. **Empty and loading states.**
   - An `EmptyState` component (title, hint, optional shortcut, optional example action).
   - A `Skeleton` component (rows at table-row height in `--raised`).
   - Use them in SQL results, the runs list, run detail, the macro page and Changes.
7. **Sparkline to run bars.** One bar per run: height is duration, fill is status, each bar links to its run, and the max value is labelled. Used on the model page's Recent runs.

**Tests:** Vitest for status kind mapping. Visual review happens in the dev server.

### Wave 3: Workflow

**Owns:**
- `src/routes/project/[id]/sql/**`;
- `src/lib/components/sql/**`;
- `common/ResultTable.svelte`;
- `codemirror.ts`;
- `DataTab.svelte`;
- `app.svelte.ts` notification code;
- `src-tauri/Cargo.toml` plugins;
- `tauri.conf.json` and capabilities;
- the app menu;
- `core.rs` `show`;
- the Changes build buttons in `src/routes/project/[id]/changes/+page.svelte` (not the list or bases).

**Tasks:**
1. Ruling 6, SQL outside the lock, with Cancel.
2. Rulings 7 and 8: notifications, window state, single instance and the menu.
3. **SQL workbench.**
   - The draft lives in the app store per project and survives navigation.
   - Column completion after a table alias or `ref()`, from index columns.
   - ResultTable: sort by header click, select cells, copy as TSV (Cmd-C), copy as CSV (button).
   - A "Compiled" toggle shows the compiled SQL.
   - History rows show time, duration and row count.
4. **Hand-offs.**
   - "Open in SQL" on the Data and Code tabs, seeding `select * from {{ ref('x') }}`.
   - The Data tab gets a limit control (100, 500, 1000).
5. **Changes builds.**
   - Defer by default when a prod manifest is configured, with a visible "with defer" toggle next to the build buttons.
   - "Copy selector" copies names, and a separate button copies `state:modified+` (Ruling 24).

**Tests:**
- Rust: `show` doesn't take the lock; cancel kills the child.
- Vitest: column completion, TSV and CSV formatting.

### Wave 4: Navigation

**Owns:**
- `SearchPalette.svelte`;
- `keys.ts`;
- `TopBar.svelte`;
- `ResourceTree.svelte`;
- `RunDrawer.svelte`;
- `CodeView.svelte`;
- breadcrumb code in `src/lib/stores`;
- the backend search index.

**Tasks:**
1. Ruling 9: search adds macros, tests and runs, and an empty query shows recent pages and commands.
2. **Shortcuts.**
   - Ruling 10: the `?` overlay.
   - Number keys switch tabs on the run page.
   - Back and forward buttons go left of the project switcher.
3. **Breadcrumbs.** Every crumb gets an href:
   - folder crumbs reveal and filter the tree at that folder;
   - "Runs / run #N", with Runs linked;
   - the section pages set their own crumb.
4. **Tree.**
   - Folders and type groups show the worst child status (error over warn over stale).
   - An "Only problems" toggle sits next to the filter.
5. **Top nav and drawer.** "Overview" becomes the first top-nav tab, and the bottom drawer is renamed "Live".
6. Ruling 17: code links.

**Tests:**
- Rust: the search index includes macros, tests and runs.
- Vitest: status roll-up; recent pages list (dedupe, cap at 8).

### Wave 5: Model page and lineage

**Owns:**
- `src/lib/components/model/**` except ModelHeader's status line and the Tests block (Wave 1) and DataTab (Wave 3);
- `src/lib/components/lineage/**`;
- `lineage.ts`;
- the new route `project/[id]/lineage`;
- the backend config and source plumbing.

**Tasks:**
1. Ruling 11: config on every resource, with header chips.
2. **Overview order.**
   - The right column runs status, then Tests, then Recent runs, then dbt-score last.
   - dbt-score is collapsed when passing.
   - A dbt-score crash shows as "dbt-score failed: <message>", separate from rule findings.
   - The owner comes from meta.owner or the group.
3. **Tests lens in lineage.**
   - Each `GraphNode` gets a rollup (all pass, some fail, none run, no tests) and a fail count.
   - The lens renders it with glyph and colour; the fail count shows on the node.
   - The status lens adds freshness for sources.
4. **Column lineage moves.**
   - Click a column row in any node to re-centre the trace on that node and column.
   - "Expand columns" per node.
   - Edge-kind labels (transformed, renamed, passthrough) in the legend.
5. Ruling 16: the selector Lineage page, with Cmd-F search in the canvas.
6. **Columns tab.**
   - A drift cell: missing, or the warehouse type against the YAML type.
   - A constraints cell.
   - Tests matched by unique id, using `TestInfo.column` from Wave 1.
7. **Source overview.**
   - Shows loaded_at_field, the warn and error thresholds, the last check age, status and max_loaded_at.
   - A "Check freshness" button runs `source freshness -s source:x`.
   - Shows the downstream count.
8. **One-hop strip** at the top of the overview: parents, the node, children, and "+N" past 4.

**Tests:**
- Rust: config extraction for a model and a seed.
- Vitest: the test rollup; the column re-centre state.

### Wave 6: Runs and health

**Owns:**
- `src/lib/components/runs/Timeline.svelte`;
- the run page's Timeline and Log tabs;
- the new Insights route;
- `src/routes/project/[id]/health/**`;
- `src/lib/components/health/**`;
- `src-tauri/src/locations/**`;
- the backend log and health plumbing.

Wave 1 must land first, because both waves touch `runs/[runId]`.

**Tasks:**
1. **Live timeline.** It renders from live node events while the run is going: running bars grow to now, with a now cursor. The Results tab also fills in live.
2. **Timeline readability.**
   - Node names inside bars when they fit, with ellipsis.
   - Colour only for err, warn and running; success bars are neutral grey.
   - The critical path shows by full opacity and a thicker stroke, not an outline.
   - StatusGlyph replaces the letter x, and the legend matches the bars.
   - Clicking a bar opens a side panel (node, timings, message, actions) instead of switching tabs.
   - A "One row per node" mode sorts rows by start time.
3. Ruling 13: parsed and stored logs, with filtering and node scoping. Ingest the production `dbt.log` per ruling 14.
4. Ruling 12: Insights.
5. **Compare with another run.** A "Compare with" picker on the run page, defaulting to the latest prod run covering the same nodes. It shows status and duration side by side per node and flags "fails here, passes there".
6. **Freshness history.**
   - Store every freshness result with a timestamp and source (local or prod).
   - Prod `sources.json` is imported from locations (ruling 14).
   - Health shows prod freshness by default when available, and a per-source strip of loaded-at age over time.
7. **Diagnostics and cost.**
   - A Health "Diagnostics" section groups log warnings and errors by event code, with counts and affected nodes. It uses local logs and prod logs.
   - Ruling 15 for query ids, rows and bytes in Results.
   - A "Most expensive" list in Insights.

**Tests:**
- Rust:
  - log line parsing and storage;
  - target folder scanning (`sources.json`, `dbt.log`, `query_log.sql`) with fixtures;
  - flakiness and median maths.
- Vitest: timeline label fitting; insights sorting.

### Wave 7: My dev base

Spec D9.

**Owns:** `src-tauri/src/changes/**`, `core/changes.rs`, the Changes list and base switcher.

**Tests:**
- Rust: a snapshot is taken after a successful build and not after `--empty`; the base resolves to the snapshot.
- Vitest: the 4 key.

### Wave 8: Compare with prod

All of the spec except D9.

**Owns:**
- the new `src-tauri/src/diff/**` and `core/diff.rs`;
- the store migration;
- the Changes row UI.

**Tests:** as in spec §5.

## Review

After each wave, or each parallel pair, two reviewers run in parallel:
- an adversarial verifier on the diff against this plan's tasks for that wave;
- a UX reviewer who takes screenshots in the dev server on 5199 against the review findings and the Global Constraints.

The builder fixes what they confirm. The orchestrator re-runs the gate and commits.
