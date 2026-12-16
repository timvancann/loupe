# loupe: Compare with prod, and the My dev base

## Goal

Two additions to the Changes page, both from the 2026-12-13 review.

**Compare with prod** answers "did my change do what I meant to the data, and nothing else?". For a changed model that has its own dev build, loupe compares the dev relation with the prod relation:
- row counts;
- columns added, removed or retyped;
- with a key, rows added, removed and changed, plus mismatches per column.

One click opens differing rows in the SQL workbench.

**My dev** answers "what is stale in my dev schema after I pulled main?". It is a fourth Changes base: the manifest of your own last successful build in loupe.

**Out of scope:**
- value distributions and histograms;
- comparing downstream (unchanged) models;
- sampling controls in the UI (the rate is automatic and shown);
- dialects other than Snowflake and DuckDB;
- comparing views and ephemerals;
- any write to a warehouse.

## Decisions

**D1. loupe generates the SQL; dbt runs it.** One `dbt show --inline "<sql>" --output json --limit 1` per model, through the same path as the SQL workbench, so profiles, targets and env overrides behave the same.
*Rejected:*
- a native warehouse driver (credentials and SDK weight);
- `dbt show` per metric (process start costs seconds, so all metrics go in one SELECT with CTEs).

**D2. Relations come from manifests.**
- The dev relation is `relation_name` in the current `target/manifest.json`.
- The prod relation is `relation_name` in the defer folder's `manifest.json`.
- Compare is only offered when the base is Production or My dev and a defer folder is configured.

**D3. Guards, checked before any query. Each failing guard shows its reason in place of the button.**
- The dev and prod relation names differ.
- The model's materialization is table, incremental or snapshot. Views and ephemerals recompute upstream, so comparing them says nothing about the change.
- Run history holds a successful local build of this node that ended after the model file's last modification time. Without one, defer may silently resolve the dev ref to prod.
- That build was not run with `--empty`.

**D4. Key inference, first match wins.**
1. A `primary_key` constraint, model-level or on a column.
2. `unique_key` in the config, when it is a string or a list of plain column names.
3. A column that has both a `unique` and a `not_null` test.

With no key, the diff falls back to row counts, schema and per-column null and distinct counts.

**D5. Sampling is deterministic and automatic.**
- Prod row count first: on Snowflake from `information_schema.tables.row_count`, else `count(*)`.
- At 10 million rows or more, both sides are filtered with `mod(abs(hash(<key>)), 100) < 10` (DuckDB: `hash()` too), so the same keys are sampled on both sides.
- The rate is stored with the result and shown in the row.
- Without a key there is no sampling. Counts are exact, and null and distinct counts use `approx_count_distinct` above the threshold.

**D6. One SELECT per model.** It computes:
- the row count on each side;
- with a key:
  - added and removed keys (full outer join on the key);
  - changed rows, where a hash over the shared non-key columns differs;
  - for each shared column, `sum(case when a.c is distinct from b.c then 1 else 0 end)` over matched keys.

Schema comes from the `columns` the compare query returns. A zero-row `select * ... limit 0` on each side gives names and types. Types are compared case-insensitively after normalising aliases (`varchar` = `text` = `string`, `number(38,0)` = `bigint` on Snowflake).

**D7. Results are stored and go stale.** A new table:

```
data_diffs (
  project_id, unique_id,
  dev_run_id,     -- the build the dev side came from
  prod_generated_at,
  ran_at,
  sample_pct,
  payload_json
)
```

The latest row per node is kept. A result is stale when a newer successful build of the node exists, or when the file changed after `ran_at`. Stale results stay visible, marked "stale".

**D8. Drill-down is a prepared query, not an API.** "Show differing rows" opens the SQL workbench with a SELECT that returns up to 50 keys where a chosen column differs, dev and prod values side by side. The user can edit it before running.

**D9. My dev base.**
- After every successful local `build` or `run` started in loupe (not `--empty`, not a Health check), loupe updates `<app cache>/projects/<id>/my-dev/manifest.json` and records the time and run.
  *Correction (Wave 7):* the snapshot is merged, not copied, because a `--select` build only puts what it built into dev:
  - model, seed and snapshot entries this run built successfully come from the new manifest; all other model, seed and snapshot entries stay as they were (an errored or skipped node keeps its old entry, and a node never built is absent, so it shows as new);
  - an ephemeral model takes its new entry when a model depending on it (directly or through other ephemerals) built successfully in this run, since dbt never lists ephemerals as built;
  - everything else (tests, macros, sources, exposures, metadata) comes from the new manifest, so it is judged against current code.

  Which runs update it, replacing "successful" above:
  - a `build` or `run` (the subcommand read from the argv dbt was started with), not `--empty`, not a Health check;
  - on the project's configured target: no `--target` typed, or the typed one is that target;
  - whose `run_results.json` and `manifest.json` both carry this run's invocation id. That covers runs that ended in error or were cancelled: the nodes that succeeded are folded in, per the rule above. Without its own run_results.json (cancelled before dbt wrote it), the run is skipped.

  The merged file is written to a temporary file and synced, then the `my_dev_snapshots` row and the rename happen in one transaction. An old snapshot that cannot be read is kept and the update is skipped. Removing a project removes `<app cache>/projects/<id>`.

  Verified by hand, not by the gate: `fixture_my_dev_merges_partial_builds` in `tests/real_dbt.rs` is `#[ignore]` and was run manually against dbt-oss 2.0.15 on 2026-12-13 (a partial build, an ephemeral, two edited models, one rebuilt; `dbt ls -s state:modified --state <snapshot>` accepts the merged manifest). Rerun it with `LOUPE_TEST_DBT=/path/to/dbt-oss-2/.venv/bin/dbt cargo test --test real_dbt -- --ignored my_dev`.
- The base kind `my_dev` (`myDev` over IPC) uses that folder as `--state`, the same way Production uses the defer folder.
- Builds from this base never defer to it; they defer to Production when it is configured, as usual.
- If no snapshot exists, the base shows "Build something first" and stays available but empty.
- Keyboard: `4` selects it, like `1` to `3` for the others.

## Design

1. **Backend.**
   - New module `src-tauri/src/diff/`:
     - `sql.rs`: a pure SQL generator behind a `Dialect` trait with Snowflake and DuckDB impls. Inputs are relations, key, shared columns and sample rate; output is a SQL string. Snapshot-tested.
     - `key.rs`: key inference over the index (D4).
     - `guard.rs`: the D3 guards as a pure function over index, history and file mtimes.
     - `parse.rs`: turns `dbt show --output json` rows into a `DiffResult`.
   - Glue in `core/diff.rs`:
     - `compare_model(project, unique_id)`;
     - `diff_results(project)`;
     - `diff_drill_sql(project, unique_id, column)`.
   - The compare query runs outside the dbt lock, like the SQL workbench after Plan 03 Task 3.1, and can be cancelled.
2. **Store.** The `data_diffs` table from D7, plus `my_dev_snapshots (project_id, taken_at, run_id)`. *Correction (Wave 7):* they come in separate steps. `my_dev_snapshots` is `user_version` 6, one row per project that each new snapshot replaces; `data_diffs` follows as 7 in Wave 8.
3. **UI.**
   - The Changes row gets a Compare button, or the guard reason in its place.
   - After a compare, the row shows inline:
     - `rows 1,204,331 to 1,204,355 (+24)`;
     - `cols +1 -0, 1 retyped`;
     - with a key, `added 24, removed 0, changed 3,112`.
   - An expandable panel lists per-column mismatch counts and percentages, each with "Show differing rows".
   - A "Compare all built" button asks for confirmation above 10 models.
   - Sample rate, prod manifest time and dev build time show in the panel footer.
4. **Errors.**
   - A failed query shows dbt's error inline in the row, and nothing is stored.
   - A missing prod relation is reported plainly ("not in prod yet"): a new model shows its dev row count only.
5. **Testing.**
   - SQL generator snapshot tests for both dialects.
   - Key inference and guard unit tests.
   - An integration test that builds the DuckDB fixture into two schemas with a seeded change (one row added, one value changed, one column added). The compare must report exactly that.
   - A Vitest for the result formatting.
6. **Corrections (Wave 8).** Decided while building; each one changes or sharpens the text above.
   - One compare is two `dbt show` calls, never one: first both sides' columns from `information_schema.columns` plus the prod row count from metadata (`information_schema.tables.row_count` on Snowflake, `duckdb_tables().estimated_size` on DuckDB), then the keyed, keyless or count query built from that schema. Reading the count from metadata means a missing prod table gives "not in prod yet" instead of an error, and it picks the sample rate before the expensive query runs.
   - "changed" counts keys where any shared column differs (`is distinct from` per column), not a row hash, so the same query gives the per-column counts. Retyped columns are listed but not compared value by value; their panel row says so.
   - A snapshot's key is `dbt_scd_id` (D4 named no rule for snapshots).
   - `key.rs` reads a slim view of the manifest (`diff/manifest.rs`, cached per mtime and size) rather than the index, since the index has no `unique_key`, constraints or test metadata.
   - The "built locally" guard (D3) counts only `build`, `run`, `snapshot` and `retry` runs on the project's target; a `show` or `compile` doesn't build anything.
   - Compares run one per project at a time; others wait as "Queued" and can be cancelled there. A failed or cancelled compare is kept in memory only (D7 stores successes), so it disappears on restart.
   - The drill-down queries use each side's own column names. Besides "Show differing rows" per column there are "Show added keys" and "Show removed keys". They carry no `limit` of their own: the SQL workbench's limit field applies.
   - Columns pair exactly by name first, then case-insensitively only where that is unambiguous; no prod column pairs twice (Snowflake's quoted identifiers are case-sensitive).
   - A relation name is parsed and re-rendered with per-dialect quoting, and SQL text containing Jinja delimiters is refused, because `dbt show --inline` renders its input as Jinja. Snowflake string literals also escape backslashes.
   - Counts follow ruling 27, all from the same keyed query:
     - With sampling, "added", "removed", "changed", "matched", the mismatches and the duplicates count the sample, and the summary line says so with an "about" estimate. Row and NULL-key counts are always full.
     - Rows with a NULL in a key column are counted per side and left out of the join.
     - Duplicate keys on either side withhold the keyed counts: a keyless profile query follows, with the reason as the key note.
     - Ignored columns are stored per model in `diff_ignored_columns`, added to migration 7 (Wave 8 had not shipped). They are left out from the next compare and named in the summary.
   - Guards (D3):
     - The file's mtime is compared with the run's start, when dbt read the files, not with the node's completion.
     - An unknown start or mtime fails the guard ("Build time unknown") instead of skipping it.
     - A build counts only when its recorded target equals the project's target, both known.
     - The build lookup filters to build, run, snapshot and retry verbs in SQL, so other runs can't push the build out of the limit.
   - A model whose prod table `information_schema` doesn't show reads "not found in prod (missing, or not visible to your role)", since a missing grant looks the same as a missing table.
   - A stale result names its reason on the row ("stale: rebuilt 25 min ago", "stale: file edited since"). The footer names the run the compare read.
   - Cancelling a queued compare ends it at once. A success clears an earlier failure or cancel, and a compare replaced by a newer one for the same model records nothing.
   - Panels stay closed after "Compare all"; only a compare started by hand opens its panel. Open panels survive leaving the page.
   - Verified:
     - Rust unit tests, with full snapshot tests of the keyed SQL for both dialects.
     - `tests/real_dbt.rs::fixture_compare_with_prod` (ignored by default, needs `LOUPE_TEST_DBT`), run by hand with dbt-core 2.0 on a scratch copy of the DuckDB fixture. Its checks:
       - the seeded change: 4 against 3 rows, added 1, changed 1, one added column, both drill-downs;
       - NULL keys: 2 in dev and 1 in prod, counted apart;
       - a duplicate key: keyed counts withheld;
       - a 10.2M-row sampled table: about 1.02M matched keys, all "changed" until its `current_timestamp` column was ignored, then 1,028;
       - the "Edited since" guard and the stale mark.
     - The Snowflake SQL is tested as text only.
