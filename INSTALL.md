# Install Loupe from source

## Prerequisites

- Git, [Node.js 24 LTS](https://nodejs.org/) with npm, and [stable Rust](https://rustup.rs/) with Cargo.
- Follow the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS. Linux needs WebKitGTK 4.1 development files and a graphical session. macOS needs Xcode Command Line Tools. Windows needs Microsoft C++ Build Tools, WebView2 and the MSVC Rust toolchain.
- To run a dbt project, use [uv](https://docs.astral.sh/uv/) and a project environment containing dbt v2 and the appropriate adapter. Loupe supports dbt-oss and full dbt. Some features, including column lineage, depend on the artifacts your dbt installation produces.

## Build and launch

Clone the repository or extract the source archive. Open a terminal in the folder containing `package.json` and `src-tauri/`. Run both commands from that folder.

```sh
npm ci
npm run tauri build -- --debug --no-bundle
```

Launch `src-tauri/target/debug/loupe` on Linux or macOS, or `src-tauri\target\debug\loupe.exe` on Windows. The executable includes the frontend. For an optimized build, omit `--debug` and use the corresponding executable in `src-tauri/target/release/`. Keep the system WebView runtime installed.

## Open your first project

1. In your trusted dbt repository, run `uv sync` alongside the project's `pyproject.toml`. Check `uv run dbt --version` and configure a development target in your dbt profile.
2. In Loupe, choose **Add folder** and select the directory containing `dbt_project.yml` or its parent. Select the project in **Projects**.
3. Check the detected dbt version and target. Start with a development database where you can safely run the project's SQL.

If Loupe cannot find dbt, check for `.venv/bin/dbt` (Windows uses `.venv\Scripts\dbt.exe`). Loupe looks for the nearest `pyproject.toml` from the project directory up to the Git root and uses the environment beside it. Without a matching file it checks the project directory itself. A global dbt installation alone will not work.

## Import run history from cloud storage

You can keep production and CI artifacts outside the Git repository. Mount or sync the cloud storage folder on your computer, then follow these steps for each project.

1. Open **Runs → Add run source** (or **Run sources** if a folder is already configured) and enter a name such as `prod` or `ci`.
2. Select **Choose folder**, pick the folder containing that project's dbt metadata, and select **Add**.
3. Check the last attempt and last successful sync for each folder under **Run sources**. If a folder is unavailable, remount it. Use **Sync** on the Runs page to pick up new runs. Loupe also scans locations when you open the project.

Open an asset’s **Overview → Run duration** and choose **7d**, **30d**, **90d** or **All**. Loupe starts with 30 days and prioritises `prod` when it has timings. **History from** switches sources without changing your dbt target. Select a point to open the asset’s run result.

The latest timing includes failures. Median, P95 and the rolling median (up to seven runs) use successful results. Trend compares the median to the preceding period of equal length. **All** and individual days have no comparison. Above 100 timed results, the chart groups all timed runs by local day and shows the median and P10–P90 band. A red diamond marks a day with a timed failure. Select a day to inspect individual runs. Skipped and untimed results remain in the table.

Loupe looks for `run/invocations/*.parquet` and `run/results/*.parquet` under the selected folder, including nested directories. These are the files dbt writes with `--metadata-dir`. Loupe reads the folder without modifying it and keeps imported history locally, even if you later remove the location.

For live development and tests, see [Contributing](CONTRIBUTING.md).
