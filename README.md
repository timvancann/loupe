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
- **Investigate runs with your coding agent.** [Open Codex or Claude Code](INSTALL.md#investigate-a-run) with read-only access to saved run metadata. Sign in through the client you already use.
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
