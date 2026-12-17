# Install Loupe

## Download an installer

Get the installer for your OS from the [latest release](https://github.com/timvancann/loupe/releases/latest). Loupe is a free project without paid Apple or Microsoft signing certificates, so both systems ask you to confirm the first launch.

- **macOS.** Open [Loupe-macOS.dmg](https://github.com/timvancann/loupe/releases/latest/download/Loupe-macOS.dmg) and drag Loupe to Applications. Open it once and dismiss the warning, then go to **System Settings → Privacy & Security**, choose **Open Anyway** and confirm. The download runs on Apple Silicon and Intel.
- **Windows.** Run [Loupe-Windows-setup.exe](https://github.com/timvancann/loupe/releases/latest/download/Loupe-Windows-setup.exe). If SmartScreen shows **Windows protected your PC**, choose **More info** and then **Run anyway**. Loupe installs for your user account without administrator rights.

You can check that a download was built from this repository by GitHub Actions before you approve it. With the [GitHub CLI](https://cli.github.com/), run `gh attestation verify <file> --repo timvancann/loupe`. Each release also lists SHA-256 checksums in `SHA256SUMS`.

On Linux, or if you prefer not to run an unsigned download, build from source.

## Prerequisites

To build Loupe from source you need the following.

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

## Investigate a run

Install Codex CLI or Claude Code, sign in through that client and make sure its executable is on Loupe’s PATH. Restart Loupe after installation. On Windows use a native executable. On macOS allow Terminal automation when prompted. On Linux use GNOME Terminal, Xfce Terminal, Konsole, Kitty, Alacritty or xterm.

Open a finished local or imported run and select **Investigate with agent**. Review the project folder and prompt, then choose **Open Codex** or **Open Claude Code**. This starts an interactive terminal session in the project using Codex read-only mode or Claude Code plan mode. Loupe supplies MCP settings for this launch only. It never requests an API key or reads your client’s credentials. Your client’s account, usage limits and billing apply.

Only use trusted projects. Opening the session submits the displayed prompt. The client can read project files, use its own configured tools and send information to its provider. Review permission requests before granting access.

### Read-only MCP

For manual configuration, use the installed Loupe executable as a stdio server with arguments `["--mcp", "/absolute/path/to/project"]`. Add that folder in Loupe first. The server reads one registered project’s local SQLite history without starting the GUI, dbt or a network listener.

- **list_runs** returns saved runs in reverse chronological order.
- **get_run** accepts a numeric **runId** and returns asset outcomes and timings, failures first.
- **asset_history** accepts **runId** and **uniqueId** and stays within the reference run’s source. Different jobs and targets can share a source.

Use **nextOffset** as **offset** to continue after 50 results. These tools expose IDs, source names, statuses and timings. They exclude commands, raw logs, SQL, query rows, profiles and environment values. This restriction applies only to Loupe’s tools.
