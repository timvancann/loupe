<p align="center">
  <img src="src-tauri/icons/logo.svg" alt="Loupe logo" width="112">
</p>

<h1 align="center">Loupe</h1>

<p align="center">A local desktop app for building, testing and troubleshooting dbt v2 projects.</p>

<p align="center">
  <a href="https://github.com/timvancann/loupe/actions/workflows/ci.yml"><img src="https://github.com/timvancann/loupe/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/timvancann/loupe/releases/latest"><img src="https://img.shields.io/github/v/release/timvancann/loupe" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-informational" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/timvancann/loupe" alt="MIT license"></a>
</p>

**What changed, what could break, and what still needs a build?** Loupe compares your local project with Git or a production manifest, traces downstream impact and checks what already passed on your target.

In the sample project below, three models changed and one already passed. Build the two outstanding models in one click, rebuild all three, or include their downstream dependencies.

![Loupe walkthrough showing selective builds, production failures, health checks, dashboard ownership, quick search, dbt-score and AI-assisted SQL](docs/media/loupe.gif)

[Open the build plan as a still image](docs/media/loupe.png) · 35-second tour with sample data

## Install

| OS | How |
| --- | --- |
| macOS (Apple Silicon and Intel) | [Download Loupe-macOS.dmg](https://github.com/timvancann/loupe/releases/latest/download/Loupe-macOS.dmg) |
| Windows (x64) | [Download Loupe-Windows-setup.exe](https://github.com/timvancann/loupe/releases/latest/download/Loupe-Windows-setup.exe) |
| Linux | [Build from source](INSTALL.md#prerequisites) |

The installers are not signed with paid certificates, so macOS and Windows ask you to confirm the first launch. [INSTALL.md](INSTALL.md#download-an-installer) shows how, and how to verify a download first.

## What it does

### Decide what to rebuild

- **Changes** shows SQL and YAML diffs, affected columns and downstream dashboards. [Compare build plans](INSTALL.md#plan-a-build) to see the dbt selectors, estimated durations and which models already passed.
- **Compare with last successful build** shows edits since a model last ran on the selected target, even after a Git commit. An amber dot marks a changed definition or dependency. Previews and SQL runner queries leave that baseline intact.

### Investigate a failure

- **Overview** brings together failing models and tests, recent runs and dbt-score findings when the project declares dbt-score. Open a model to see which rules failed and its custom YAML metadata.
- **Runs** puts local builds beside production and CI runs from [mounted artifact folders](INSTALL.md#import-run-history-from-cloud-storage). Inspect a failure, trace skipped dependencies and prepare a local reproduction. Loupe reads imported artifacts without modifying them.
- **Health** shows source freshness over time and flags differences between documented columns and the warehouse catalog, including missing columns and type mismatches.

### Find the right data

- **Quick search** opens with **⌘K** on macOS or **Ctrl+K** on Windows and Linux. Find a column, test, macro or run, or type `>` to enter a dbt command.
- **Exposures** connect dashboards to their upstream models, owners, links and custom `meta` fields. On a model, follow a relationship to the referenced column or inspect composite keys and constraints.
- **Ask SQL** uses [Codex or Claude Code](INSTALL.md#set-up-ai-clients) to draft SQL and Jinja from a question and selected project metadata. Review the assumptions and query before running it. You can also [investigate a failed run](INSTALL.md#investigate-a-run) with either client.

## Get started

Loupe runs dbt from each project’s own `.venv`. You need a dbt v2 project with a [uv](https://docs.astral.sh/uv/) environment that contains dbt and your adapter.

1. Run `uv sync` beside the project's `pyproject.toml`.
2. In Loupe, choose **Add folder** and select the folder containing `dbt_project.yml`.
3. Check the detected dbt version and target before you run anything.

Open only trusted projects and check the active target before running a build. Commands can query or modify your warehouse. [INSTALL.md](INSTALL.md#open-your-first-project) has the full walkthrough.

## More

- [Install and set up](INSTALL.md)
- [Contribute](CONTRIBUTING.md)
- [Report a security issue](SECURITY.md)
- [MIT license](LICENSE)
