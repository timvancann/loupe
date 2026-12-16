# loupe: Changes and Health

## Goal

Two pages that answer what v1 can't.

**Changes** answers "what did I change, and what does it affect?". It compares the working tree with a git ref or with the production manifest, lists the changed nodes and everything downstream, and builds exactly that slice in one click.

**Health** answers "is anything broken or stale?" with three checks:
- the warehouse connection;
- source freshness;
- schema drift between the warehouse and the YAML.

Both keep loupe's rule: it views and runs, never edits. Nothing here writes into the project folder or `.git`, apart from the dbt commands the user starts and the artifacts dbt itself writes to `target/` for Health checks (§3).

**Out of scope:**
- fetching the production manifest from cloud storage (artifact locations, a separate spec);
- runs from remote orchestrators;
- failing rows behind tests;
- performance trends;
- writing YAML for undocumented columns;
- column-level impact;
- data diff;
- dimming the lineage view to the impact set;
- a "Run all" for Health.

## Decisions

**D1. Changed nodes come from dbt's own `state:modified`, never from our own manifest diff.** dbt knows which config, macro and contract changes count. loupe asks dbt for the roots and computes downstream itself, so it can group by depth. The only classification loupe adds is *new*, *deleted*, *disabled* and *renamed* (§1.5), which `state:modified` doesn't report.

*Rejected:*
- comparing checksums ourselves (it misses dbt's semantics and drifts from what `--select state:modified` builds);
- `state:modified+` in one call (no depth, and no control over snapshot roots, D4).

**D2. The base is one of three.**
- *Uncommitted*: the base is `HEAD`.
- *Branch*: the base is the merge base with the default branch. The default branch comes from `origin/HEAD`, else `origin/main`, else `origin/master`, else local `main` or `master`.
- *Production*: the base is the v1 defer folder's `manifest.json`.

Against Production, anything merged to main after your branch point also shows up as changed or deleted. That is how `state:modified` against prod works, and the page says it in its base line (§2.1).

*Rejected:* Production only (most projects don't publish one), git only (a git base can't drive defer, D5).

**D3. A git base is parsed from `git archive` into loupe's cache, isolated from the project.**
- loupe extracts `git archive <sha>` into `<app cache>/bases/<project>/<key>/`.
- The key is the sha, the target, the dbt version and the hash of `package-lock.yml`.
- It parses in the project's subfolder of that archive (`git rev-parse --show-prefix`), so a project in a subfolder of a repo works.
- The parse runs with these flags:
  - `--profiles-dir` from loupe's own profiles lookup (a gitignored `profiles.yml` is missing from the archive, and the `~/.dbt` fallback would change every relation);
  - `--packages-install-path <key>/dbt_packages`;
  - `--target-path <key>/target`.
- **Packages:** when the base's `package-lock.yml` hash equals the head's, loupe copies the head's `dbt_packages` into the cache folder first. Otherwise dbt installs the base's packages there itself. That needs the network; when offline, the parse fails and the page says so.
- The project's own `dbt_packages`, `target/` and `.git` are never written.
- The last three keys per project are kept.

Known differences from a real checkout: gitignored or generated models and seeds show as *new*; Git LFS seeds are pointers; submodules and `export-ignore` paths are missing. The page lists these in its help popover.

*Rejected:*
- `git worktree` (it writes into `.git`);
- checkout or stash (they touch the working tree);
- sharing the head's `dbt_packages` (in v2 a parse installs packages, which would overwrite the user's folder when the locks differ).

**D4. Root types.** Roots are asked in two `dbt ls` calls:
- `state:modified` for models, seeds, sources and exposures;
- `state:modified.body` for snapshots.

Against prod every snapshot looks modified, because its relation resolves to another database. Some Slim CI workflows drop snapshots for that reason; `.body` keeps the ones that were really edited.

Tests are never roots: a changed test shows as a count on its model. Unit tests, semantic models, metrics and functions are left out of this version deliberately. The page says so in its help popover.

**D5. One defer setting, and git bases never defer.**
- Defer stays the v1 command-bar toggle (`projects.defer_enabled`); the Changes page has no toggle of its own.
- `build_changes` passes the defer state explicitly instead of letting the runner add it.
- With a git base it passes none, so Build never defers, whatever the command-bar toggle says.
- With the Production base it adds `--defer --favor-state --state <folder>` when the toggle is on. `--favor-state` is missing from `--help` in dbt 2.0.18, but is accepted: it exits 0, while an unknown flag exits 2.
- The full command is always shown under the Build buttons (§2.5).

This amends v1 §3.1, which allowed only `--target` and `--defer --state` as added flags. Internal calls (§1.4, D3) may also add `--state`, `--target-path`, `--packages-install-path`, `--profiles-dir`, `--output` and `--resource-type`. User-started commands still only get `--target` and defer.

**D6. Build runs an explicit list.**
- *Build changed* runs `build -s <roots>`; *Build impacted* runs `build -s <roots with +>`. The list is built from the roots on screen.
- Selector forms per type: `name` for models, seeds and snapshots; `name.vN` for versioned models; `source:src.table`; `exposure:name`.
- *Copy selector* copies the same string.
- No cap: a large macro change yields a long argument list, but even 2000 names stay far below the OS argument limit.

*Rejected:* `--select state:modified+` (it can differ from the list shown, D4).

**D7. Health uses dbt commands and artifacts, never our own information_schema queries.**
- Connection is `dbt debug --connection`.
- Freshness is `dbt source freshness` and its `sources.json`.
- Drift compares `catalog.json` with the manifest; the catalog comes from `dbt docs generate --write-catalog`.

Each check runs only on demand and stores its result. A result is never marked out of date because the manifest was re-parsed (that happens on every save):
- Connection and Freshness show their age;
- Drift is out of date when a node it reports on was built after the catalog's `generated_at`.

*Rejected:* checks on project open (warehouse traffic, and freshness can involve hundreds of sources), adapter-specific information_schema queries.

**D8. Change markers are git-style badges.** `A` (new), `M` (modified), `D` (deleted), `R` (renamed) and `Off` (disabled), in a 14px bordered mono badge. They are never filled with colour, so they can't be read as a status. The badge goes after the name and before the status glyph, with a tooltip such as "modified vs merge base". It appears in the tree, search, the lineage nodes, the model page header and the Changes page.

*Rejected:* `+` and `x`, which are already the lineage expand stub and the error glyph.

## Design

### 1. Changes: computing the change set

1. **Settings.** The base kind is stored per project, default *Branch*. This needs a new column, so the store gets a `PRAGMA user_version` migration (§4.2).
2. **Git.** loupe runs `git -C <project> rev-parse --show-toplevel --show-prefix HEAD`, then `merge-base HEAD <default>`. Errors, each written for the user:
   - not a git repo (only Production is offered);
   - no commits yet;
   - no merge base (shallow clone: "fetch with `git fetch --unshallow`");
   - on the default branch with Branch selected ("You're on main: nothing to compare. Use Uncommitted.");
   - the defer folder has no `manifest.json`.
3. **Base manifest.** For Production, `<defer folder>/manifest.json`. For a git base, the cache from D3, parsed on a miss.
4. **Roots.**
   - The two `dbt ls` calls from D4, each with `--state <base> --output json --target-path <app cache>/ls/<project>`. ls rows arrive as JSON strings in `data.msg` of the `Z052` log events.
   - They and the base parse are *internal*: they take the project's dbt lock, never appear in run history or the run pill, and call `drain_parse` afterwards like other internal captures.
   - While another run holds the lock, the page shows "Waiting for the current run (build 37/212) to finish".
5. **Current manifest and classification.** `<ls target>/manifest.json`, freshly parsed by the first `ls`, is the current manifest for everything below, not the index. The index can lag behind or sit on an older parse. Each root and each base-only node is classified:
   - *new*: not in the base;
   - *modified*: in both;
   - *disabled*: in the current manifest's `disabled`;
   - *renamed*: a deleted and a new node whose files git reports as one `R` rename, shown as one row;
   - *deleted*: in the base, gone now, not disabled. Only models, seeds, snapshots and exposures count.
6. **Impact.** A breadth-first walk over the current manifest from all roots. It gives every downstream node with its depth (shortest distance from any root) and the roots it is reached from (*via*). Tests attach to their nodes as counts. Exposures reached are listed separately.
7. **Changed files.** `git diff --name-status --relative -z <base sha>` plus untracked files from `git status --porcelain -z`. Not shown for Production.
8. **Recompute.** On page open, Refresh and base change, and after a manifest reload while the page is open (debounced 2 s). Results stay in memory per project, tagged with the base key and the manifest time.

### 2. Changes: page

1. **Header.** A segmented control `[Uncommitted] [Branch] [Production]` (keys `1` `2` `3`), with a muted line under it saying what it compares:
   - `vs merge base of feature/x and origin/main at a1b2c3d, 6 commits, 3 uncommitted files`
   - `vs ~/prod/manifest.json, generated 2 d ago, includes changes merged since you branched`

   The warn glyph shows when the prod manifest is more than 24 h old. Refresh (`r`) sits next to it.
2. **Filter chips** replace a summary sentence, each with a count: `4 changed`, `37 downstream`, `failing 2`, `incremental 6`, `no tests 14`, `exposures 2`. Clicking a chip filters the list; clicking it again clears the filter.
3. **Changed.** Root rows show the D8 badge, the type colour, the name, the file and the latest status. Deleted, disabled and renamed rows follow. Below them is a collapsed line, "4 changed files dbt doesn't count", which opens the files that map to no node.
4. **Impact.** Grouped by depth. Depth 1 starts open; deeper groups start collapsed as "Depth 3: 84 nodes, 1 failing". Within a group, rows sort by failing, then incremental, then no tests, then name.
   - Columns: type, name, materialization, latest status, test count, and *via* (muted, the root names).
   - Flags: *failing*, *incremental* ("may need `--full-refresh`"), *no tests*, *exposure*, *not built yet* (no successful build in local run history, ephemeral models excluded).
   - The list is virtualised like the run results table.
   - The v1 right-click menu works on every row.
5. **Actions.**
   - `[Build 4 changed]` (`b`), `[Build 37 impacted]` (`B`), `[Copy selector]`, `[Show in lineage]` (`l`, opens the lineage view focused on the roots).
   - Under the buttons, the exact command in mono, as the command bar shows it.
   - With a git base, a line sits next to the buttons, not as a footnote: "Builds without defer: upstream models must already exist in your dev schema."
   - More than 50 nodes needs a second click: "Build 312 impacted, click again to start".
   - While a recompute is pending (after a save, or waiting for the lock), the Build buttons are disabled. The old list stays visible but dimmed, with "Recomputing after save".
6. **Entry points.**
   - `Changes` and `Health` tabs in the top nav, next to Runs and SQL.
   - Search palette entries for both pages, plus the commands "Build impacted" and "Run health check".
   - The model page header shows its D8 badge.
   - The project home shows one line, "feature/x: 4 changed, 37 downstream [Open]", only when a change set is already in memory, so it never starts `dbt ls` by itself.

### 3. Health

1. **Page.** One status line per check opens the page, then a section per check, each with its own Run button (`r` runs the focused section). Example (glyphs from StatusGlyph):

   ```
   ok    Connection  ok, snowflake dev                     ran 4 min ago
   none  Freshness   not configured on any of 200 sources
   warn  Drift       2 documented columns missing in warehouse   catalog 3 d old
   ```

   While a check runs, the previous result stays under "Running (1:12), showing results from 2 h ago", with Cancel. A running check holds the project's dbt lock, so builds queue behind it; the page says so. Checks are ordinary runs and appear in run history.
2. **Connection.** `dbt debug --connection`. It shows ok or failed, the target, the adapter and dbt's message. On failure it shows the last 50 log lines.
3. **Freshness.**
   - **No source configured.** loupe can tell from the manifest without touching the warehouse. Run is then disabled with the text "No source has a freshness config, so running would check nothing." Instead the section shows a copyable YAML snippet (`loaded_at_field`, `freshness.warn_after`, `freshness.error_after`) and the 10 sources with the most downstream models, as where to start.
   - **Otherwise** it runs `dbt source freshness` and reads `target/sources.json`, falling back to the JSON log events. The list shows error, warn, pass and runtime error, sorted by how close each source is to its error limit, with the loaded-at age against warn and error on each row. Unconfigured sources are counted in one line.
4. **Drift.** Compares the raw manifest `columns` (not the index, which merges catalog columns in) with `catalog.json`, case-insensitively, for models, seeds, snapshots and sources:
   - *documented, not in warehouse* (shown first);
   - *type differs*: only where YAML declares `data_type`, after normalising both sides (lower case, size and precision dropped, Snowflake synonyms mapped: `varchar(16777216)` equals `varchar`/`text`/`string`, `number(38,0)` equals `int`);
   - *not built yet*: no catalog entry, ephemeral excluded;
   - *in warehouse, not documented*: filter off by default.

   Results are grouped by model, filterable by kind and folder, and each row links to the model page. *Refresh catalog* runs `dbt docs generate --write-catalog`. That rewrites `manifest.json`, so the index reloads and an open Changes page recomputes. The catalog's age shows next to the results.
5. **Model page.** A chip only for real breakage: "2 columns missing in warehouse", "freshness warn 26 h". It links to the Health section. Undocumented columns stay in the existing "documented n/m" count.

### 4. Backend

1. **Modules.**
   - `changes/`: git calls via `tokio::process`, the base cache (D3), roots, classification, impact and changed files.
   - `health/`: the three checks and their parsers.
   - `core.rs` exposes `changes(project, base)`, `build_changes(project, kind)` (D5, D6), `run_health_check(project, kind)` and `get_health(project)`.
2. **Store.**
   - A `PRAGMA user_version` migration adds `projects.change_base TEXT` and a table `health_checks (project_id REFERENCES projects ON DELETE CASCADE, kind, ran_at, status, payload_json, UNIQUE(project_id, kind))`.
   - The table is written with an upsert.
   - Existing databases are at version 0 and migrate on open.
3. **Commands.** `get_changes`, `set_change_base`, `build_changes`, `run_health_check`, `get_health`. Change sets are awaited commands. Health checks are runs, reported through the existing run events.
4. **Watcher.** Writes in the app cache are outside the project and never seen. The Health checks' writes to `target/` (`sources.json`, `catalog.json`, `manifest.json`) are artifact changes and reload as in v1 §7.

### 5. Testing

1. **Rust unit tests.**
   - Classification from two small manifests: new, modified, deleted, disabled, renamed.
   - The impact walk with depth, *via* and exposures.
   - Default-branch resolution and its fallbacks, with git output stubbed.
   - Selector strings per node type, including versioned models and sources.
   - The `Z052` ls event parser on a recorded stream.
   - The `sources.json` parser.
   - Drift with type normalisation on a recorded catalog and manifest.
   - Defer args: a git base with defer on gives no `--defer`; Production with defer on gives `--defer --favor-state --state`.
   - The store migration from version 0.
2. **Integration tests** in the DuckDB fixture project, which the test turns into a git repo:
   - edit a model, and *Uncommitted* finds it and, with impact, its child;
   - add, delete, disable and rename a model;
   - edit only a comment, which shows as a changed file without being a root;
   - the project in a subfolder of the repo;
   - a gitignored `profiles.yml` in the project folder;
   - a package lock that differs between base and head;
   - afterwards, the user's `target/`, `dbt_packages/` and `.git` are byte for byte unchanged.
3. **Frontend.** Vitest for depth grouping and sorting, the chip filters and the Build confirm threshold.
4. **On the reference project, before calling it done.** Read-only runs plus one user-started build of the impacted set:
   - *Branch* on a feature branch;
   - *Production* against a downloaded `latest.json`, with no snapshot showing as a root;
   - Health showing the empty freshness state;
   - verify that `docs generate --write-catalog` writes `catalog.json` on v2.
