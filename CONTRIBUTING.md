# Contributing to Loupe

For a bug report, include your OS, Loupe revision, dbt version and adapter, the smallest steps that reproduce the problem, and what you expected to see. Use synthetic data. Follow [SECURITY.md](SECURITY.md) for sensitive reports.

## Local development

Install the [prerequisites](INSTALL.md#prerequisites) and run `npm ci` at the repository root. Choose one development mode at a time. Both use port 5173.

- `npm run tauri dev` starts the Rust desktop app and Vite together. Use a disposable dbt project with a development target.
- `npm run dev` starts the SvelteKit UI with mock data. It requires no dbt credentials and does not exercise the native backend.

Frontend code lives in `src/`. Rust commands, dbt integration and local storage live in `src-tauri/src/`.

## Check your changes

From the repository root, run the frontend checks and then the Rust checks.

```sh
npm test
npm run check
npm run build
cd src-tauri
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Install Clippy with `rustup component add clippy` if needed. The default tests use local fixtures. Some ignored tests execute real dbt commands or read external artifacts. Review the instructions in [real_dbt.rs](src-tauri/tests/real_dbt.rs) before opting in.

CI runs these checks for every pull request, with the Rust checks on macOS, Windows and Linux.

## Releases

Set the same version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, then push a matching tag such as `v0.2.0`. The release workflow builds the macOS and Windows installers and opens a draft GitHub Release with checksums and build attestations. Download and test the installers before publishing the draft. To try the build without releasing, run the workflow manually from the Actions tab.

## Pull requests

Keep the change focused, explain the user-visible effect, and include a regression test for bug fixes. List the checks you ran and any you skipped. Check your diff for private paths, identifiers, credentials and warehouse data before committing. Use a GitHub no-reply address if you want to keep your commit email private.
