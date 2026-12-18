<p align="center">
  <img src="src-tauri/icons/logo.svg" alt="Loupe logo" width="112">
</p>

<h1 align="center">Loupe</h1>

<p align="center">A desktop app for exploring and running dbt v2 projects.</p>

<p align="center">
  <a href="https://github.com/timvancann/loupe/actions/workflows/ci.yml"><img src="https://github.com/timvancann/loupe/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/timvancann/loupe/releases/latest"><img src="https://img.shields.io/github/v/release/timvancann/loupe" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-informational" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/timvancann/loupe" alt="MIT license"></a>
</p>

Pick a model to inspect its SQL, follow its upstream and downstream dependencies, and see what happened in recent runs. Compare changes against a Git branch or a production manifest before building affected models.

## Install

| OS | How |
| --- | --- |
| macOS (Apple Silicon and Intel) | [Download Loupe-macOS.dmg](https://github.com/timvancann/loupe/releases/latest/download/Loupe-macOS.dmg) |
| Windows (x64) | [Download Loupe-Windows-setup.exe](https://github.com/timvancann/loupe/releases/latest/download/Loupe-Windows-setup.exe) |
| Linux | [Build from source](INSTALL.md#prerequisites) |

The installers are not signed with paid certificates, so macOS and Windows ask you to confirm the first launch. [INSTALL.md](INSTALL.md#download-an-installer) shows how, and how to verify a download first.

## What it does

- **Run history outside the repo.** [Connect a mounted cloud storage folder](INSTALL.md#import-run-history-from-cloud-storage) to see production and CI runs alongside local runs. Loupe reads the artifacts without modifying them.
- **Spot edits since a build.** An amber dot marks a model or snapshot whose definition or dependencies changed since its last successful local build on the selected target. Right-click it and choose **Compare with last successful build** for source SQL and declared column changes. Loupe runs an isolated dbt parse for this check and keeps the last successful definition locally. Previews and SQL runner queries leave it intact.
- **Inspect YAML declarations.** Expand **Constraints and relationships** in a model’s Overview or follow a reference from Columns. In Changes, open the YAML path or the **YAML** link beside the SQL file to review its Git diff.
- **Plan a build.** [Check verification and timing estimates](INSTALL.md#plan-a-build), trace affected columns and choose which changes to build.
- **Draft SQL from a question.** [Set up Codex or Claude Code](INSTALL.md#set-up-ai-clients) and review the project context, SQL and assumptions before running a query.
- **Investigate runs.** [Trace a failure](INSTALL.md#investigate-a-run) through dependencies or request a summary from Codex or Claude Code inside Loupe. Sign in through the client you already use.
- **Project-specific uv environments.** Loupe runs dbt from each project's `.venv`, so projects can use different dbt versions and adapters without switching environments by hand.

## Get started

You need a dbt v2 project with a [uv](https://docs.astral.sh/uv/) environment that contains dbt and your adapter.

1. Run `uv sync` beside the project's `pyproject.toml`.
2. In Loupe, choose **Add folder** and select the folder containing `dbt_project.yml`.
3. Check the detected dbt version and target before you run anything.

Open only trusted projects and check the active target before running a build. Commands can query or modify your warehouse. [INSTALL.md](INSTALL.md#open-your-first-project) has the full walkthrough.

## More

- [Install and set up](INSTALL.md)
- [Contribute](CONTRIBUTING.md)
- [Report a security issue](SECURITY.md)
- [MIT license](LICENSE)
