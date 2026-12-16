# Loupe

Loupe is a desktop app for exploring and running dbt v2 projects. Pick a model to inspect its SQL, follow its upstream and downstream dependencies, and see what happened in recent runs. Compare changes against a Git branch or a production manifest before building affected models.

- **Run history outside the repo.** [Connect a mounted cloud storage folder](INSTALL.md#import-run-history-from-cloud-storage) to see production and CI runs alongside local runs. Loupe reads the artifacts without modifying them.
- **Investigate runs with your coding agent.** [Open Codex or Claude Code](INSTALL.md#investigate-a-run) with read-only access to saved run metadata. Sign in through the client you already use.
- **Project-specific uv environments.** Loupe runs dbt from each project's `.venv`, so projects can use different dbt versions and adapters without switching environments by hand.

Open only trusted projects and check the active target before running a build. Commands can query or modify your warehouse.

[Install from source](INSTALL.md) · [Contribute](CONTRIBUTING.md) · [Report a security issue](SECURITY.md) · [MIT license](LICENSE)
