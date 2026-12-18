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

## Plan a build

In **Changes**, expand **Build plan** to compare commands and estimated durations. **Verification by model** links to the latest relevant local run on the selected target. When a definition differs, **View diff** compares the saved run with the current Changes snapshot. Pick a model, test or macro to inspect what changed. The full diff requires both snapshots. A verified model has a matching saved definition, including upstream definitions, and passed its attached data tests in the same build. This checks code and test outcomes. It cannot confirm the contents of upstream tables or changes made outside Loupe. Builds before this feature, missing snapshots and changes to definitions can all require another check.

**Outstanding** selects changed models, seeds and snapshots that still need a successful check. The first build button and **B** select only outstanding work when some changes are already covered. To rebuild everything in the change set, expand **Build plan** and choose **Changed**. Models already built without data tests are shown separately. **Impacted** includes the changed assets and their downstream dependencies. The recommendation considers column changes, indirect changes and downstream failures. Review the target, command and defer setting before starting a build.

Estimates use successful task medians from up to 20 recent local runs on this target. The low end assumes independent tasks run together and the high end assumes they run one at a time. Both exclude startup and missing timings. Actual times can fall outside this range.

Open **Column impact** to trace a current or previous column name. Loupe compares declared columns on assets listed in Changes and includes available results from current production comparisons. A rename can appear as a removal and an addition. Missing or older lineage can hide consumers. Exposures are associated with the asset, so they may use different columns.

## Set up AI clients

Open **Settings** from the top bar or press **Cmd+,** on macOS or **Ctrl+,** on Windows and Linux. Under **AI clients**, select Codex or Claude Code. Loupe looks for existing CLI installations. **Detected** means the executable was found. Sign in through the client in your terminal with `codex login` or `claude auth login`. Restart Loupe after changing PATH.

The preferred client applies to SQL drafts and run investigations across projects on this device. If it is unavailable, check the alternate client shown before sending. Leave **SQL model** blank for the CLI default or enter a model ID supported by that client. **SQL context** lets you opt into sharing asset descriptions. Save settings to keep your choices.

## Draft a query

In **SQL → Ask SQL**, describe what you want to find. Loupe searches the current project index locally. **Review context** shows the adapter and the exact asset metadata selected for your question. The selection includes up to 100 assets within a 48,000-byte metadata budget, up to 100 columns and 20 upstream IDs per asset. Mention specific models or columns to help narrow the search.

Ask SQL always requests a query, including for yes/no questions. For example, “Do all sources have a customer_id?” should produce a check for missing columns. Review **Assumptions** for scope limits, especially on large projects. Loupe rejects explanation-only responses. Repeated queries can use dbt Jinja loops over literal lists of names or pairs with `ref`, `source` and `if not loop.last` separators. Use **Compiled** in the editor to inspect the expanded SQL. Generated drafts exclude arbitrary macro calls.

**Generate SQL** sends your question and the displayed metadata to the selected client. Its provider may charge for use. Loupe leaves editor contents, logs, project files and result rows out of the prompt. Check the suggested SQL and assumptions, particularly joins and filters. **Use in editor** transfers the draft and keeps a different previous draft in query history. Only **Run** executes it. Generated SQL is untrusted and may be incorrect or expensive.

For existing SQL, use **Open in SQL** beside the compiled preview. Right-click a model and choose **Open in SQL → Select all columns** or **Compiled SQL**. The editor suggests dbt assets after FROM and JOIN, columns from known tables, and SQL keywords and functions based on context and adapter.

## Investigate a run

For a failed run, choose **Trace failures** to see upstream failures, skipped dependencies, possible exposure impact and recent results from the same source. Paths use the current graph up to 100 steps away. They can differ from the graph at run time. This view works without an agent.

Install Codex CLI or Claude Code, sign in through that client and make sure its executable is on Loupe’s PATH. Restart Loupe after installation. On Windows use a native executable. Use a recent CLI version that supports structured output.

Open a finished local or imported run and select **Investigate with agent**. Choose your client and how to investigate.

- **Summary in Loupe** runs the client in a temporary working directory without opening a terminal. **Summarize run** sends the run ID, status and up to 50 asset IDs, statuses and timings, failures first. Loupe excludes project files, logs, SQL and credentials from the input. Verify the generated summary, evidence and suggested next step against the results. Closing the dialog stops an active request. Loupe allows one summary at a time and stops after two minutes.
- **Interactive terminal** opens Codex in read-only mode or Claude Code in plan mode in the project folder. Review the project and prompt before launching. Loupe supplies MCP settings for this launch only. On macOS allow Terminal automation when prompted. On Linux use GNOME Terminal, Xfce Terminal, Konsole, Kitty, Alacritty or xterm.

Only use trusted projects and clients. Both modes send information to the client’s provider. Your account, usage limits and billing apply, even if you stop a request. Loupe never requests an API key or reads your client’s credentials. Interactive sessions can read project files and use configured tools. Review permission requests before granting access.

### Read-only MCP

For manual configuration, use the installed Loupe executable as a stdio server with arguments `["--mcp", "/absolute/path/to/project"]`. Add that folder in Loupe first. The server reads one registered project’s local SQLite history without starting the GUI, dbt or a network listener.

- **list_runs** returns saved runs in reverse chronological order.
- **get_run** accepts a numeric **runId** and returns asset outcomes and timings, failures first.
- **asset_history** accepts **runId** and **uniqueId** and stays within the reference run’s source. Different jobs and targets can share a source.

Use **nextOffset** as **offset** to continue after 50 results. These tools expose IDs, source names, statuses and timings. They exclude commands, raw logs, SQL, query rows, profiles and environment values. This restriction applies only to Loupe’s tools.
