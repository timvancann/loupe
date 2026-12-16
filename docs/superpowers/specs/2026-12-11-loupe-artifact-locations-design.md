# loupe: artifact locations

## Goal

Show runs that happened elsewhere (production, CI, a colleague's machine) next to local runs, without knowing anything about the orchestrator. Each location is a local folder that dbt v2 wrote into with `--metadata-dir` (`DBT_METADATA_DIR`). It is usually a mounted or synced storage container.

**Out of scope:**
- reading object storage directly (no Azure, S3 or GCS SDK);
- per-invocation JSON artifact folders (`run_results.json` copies);
- writing to a location;
- Dagster or other orchestrator APIs.

## Decisions

**D1. A location is a folder, read only.** loupe never writes inside it. Mounting or syncing is the user's job (rclone, `az storage blob sync`, a network share). *Rejected:* an `object_store` client (credentials, SDK weight and a cloud-specific setup screen, all for what a mount already does).

**D2. The layout is dbt's own metadata layout, found recursively.** loupe reads every `run/invocations/*.parquet` and `run/results/*.parquet` under the folder, at any depth, because some deployments write one subfolder per pod. Rows are joined on `invocation_id`. The schema was verified on dbt 2.0.18:
- `run/invocations`: `invocation_id`, `command`, `status`, `selector`, `cli_args`, `target_name`, `git_sha`, `git_branch`, `elapsed_secs`, `node_count`, `dbt_version`, `ingested_at`;
- `run/results`: `invocation_id`, `unique_id`, `status`, `message`, `execution_time`, `thread_id`, `failures`, `relation_name`, `adapter_response`, `timing` (JSON text), `ingested_at`.

**D3. Imported runs live in the same run history, labelled by location.**
- They are stored in SQLite like local runs, with `runs.source` set to the location name and `runs.external_id` set to the `invocation_id`, which is unique per source.
- Importing is idempotent: an invocation already stored is skipped.
- Only `build`, `run`, `test`, `seed` and `snapshot` invocations are imported. Parse, compile and ls are skipped.

**D4. Import is on demand plus on project open, never a watcher.** A mounted container over FUSE is slow to watch and may not send events. loupe scans when the project opens and when the user presses *Sync* on the Runs page. A scan only lists files and reads the parquet files it hasn't seen before. Seen files are remembered by path, size and mtime.

**D5. Production base stays the defer folder.** The metadata layout has no `manifest.json`, so Changes keeps using the v1 defer folder for its Production base. That folder can be synced from separate storage. *Rejected for now:* deriving a manifest from the info schema parquet.

## Design

1. **Settings.** Per project, a list of locations `{name, path}`, stored in a new table `artifact_locations (project_id, name, path, UNIQUE(project_id, name))`. They are edited on the Runs page through a small "Locations" popover: add with a folder picker and a name (default `prod`), remove, and see the last scan's time and result. Validation: the folder exists, and the name is 1 to 24 characters from `[a-z0-9-]`.
2. **Scan.**
   - Walk the folder with `walkdir`, skipping hidden folders, and keep files matching `run/invocations/*.parquet` and `run/results/*.parquet`.
   - Read new files with the `parquet` crate, which loupe already uses.
   - For each invocation not yet stored, insert a run (`command` from `command` plus `selector`, `target`, `started_at = ingested_at - elapsed_secs`, `ended_at = ingested_at`, `status`, `source`, `external_id`) and its node results.
   - Node results take their `started_at` and `completed_at` from the `execute` entry in `timing`, falling back to `compile`, the same rule as `run_results.json`.
   - Node names come from the current index, else the last segment of the unique_id.
   - Results whose invocation file hasn't been seen yet wait for the next scan.
   - A scan of 10 000 files must finish in under 5 s on a local disk. It runs off the UI thread and reports a count when done.
3. **Store.**
   - Migration: `runs.source TEXT NOT NULL DEFAULT 'local'`, `runs.external_id TEXT`, `UNIQUE(project_id, source, external_id)`.
   - The `artifact_locations` table.
   - A table `location_files (project_id, path, size, mtime)` for D4.
   - This shares the `user_version` migration from the Changes and Health spec.
4. **UI.**
   - The Runs page gets a source filter: all, local, or each location. Imported runs show a bordered text badge with the location name, never a coloured bar.
   - Run detail works the same for imported runs: results table, timeline (lane packing works on any timings), critical path. There is no raw log, and the page says "Imported from prod, no log available".
   - The model page's recent runs and duration trend include imported runs, with their badge.
   - A *Sync* button with a spinner, and the last sync time.
5. **Errors.**
   - The folder is missing: the location shows "not found" and is skipped.
   - A parquet file is unreadable or has an unexpected schema: that file is skipped and counted, and the first error is shown in the popover.
   - A scan never fails the project open.
6. **Testing.**
   - Rust unit tests build parquet fixtures in the test: two invocations, nested folders, a corrupt file, and a second scan that imports nothing new.
   - Store migration tests from version 0.
   - Vitest for the source filter.
   - Check on the real scratch metadata from the DuckDB fixture project, built twice with `--metadata-dir`.
