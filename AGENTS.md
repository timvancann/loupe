# Working on Loupe

Loupe is a local Tauri 2 desktop app for dbt v2 projects. The SvelteKit UI also runs in a browser with mock data. These instructions apply throughout the repository.

## Start here

- Read [README.md](README.md) for user-facing behavior and [INSTALL.md](INSTALL.md) for prerequisites. Treat `docs/superpowers/` as design history. Check current code and tests before relying on an old plan.
- Run `git status --short` and preserve unrelated edits. Keep changes focused. Avoid reformatting unrelated code or regenerating lockfiles during setup.
- Use Node.js 24 LTS and `npm ci` at the repository root. Native development also needs stable Rust and the Tauri system dependencies for your OS.
- Choose one development mode at a time. Both use port 5173. Run `npm run dev` for the mock UI or `npm run tauri dev` for the desktop app with its own Vite server.

## Follow the change through the app

- **UI.** Start in `src/routes/` and `src/lib/components/`. Follow existing Svelte 5 runes patterns. Keep shared state in `src/lib/stores/` and test pure TypeScript logic alongside its module. Preserve keyboard navigation and focus when changing menus, dialogs or shortcuts.
- **Desktop API.** The contract is handwritten. Update Rust payloads in `src-tauri/src/types.rs`, thin command wrappers in `src-tauri/src/commands.rs`, and the corresponding types and calls in `src/lib/api.ts` together. Register new commands in `src-tauri/src/lib.rs`. Check serialized field names, nullable values and event payloads. Mirror behavior in `src/lib/mock.ts` so browser development still works.
- **Backend.** Keep orchestration in `src-tauri/src/core.rs` and its submodules so tests can call it without Tauri. Use `Store::call` for SQLite work. Append schema changes to `MIGRATIONS` in `src-tauri/src/store.rs` and test upgrading a populated database.
- **Live runs.** The backend owns run state. Subscribe to `run-update` before fetching `activeRun`. Preserve per-project isolation and discard duplicate or stale sequence numbers in `src/lib/runState.ts`. Test late snapshots and cancellation when changing this flow.

## Protect projects and run history

- Respect each project's uv environment. Reuse `src-tauri/src/project/env.rs` to resolve dbt and environment variables. Keep argument validation and process handling in `src-tauri/src/dbt/runner.rs`. Pass arguments directly to the executable. Never evaluate user commands through a shell.
- Artifact locations can be mounted cloud storage outside the checkout. Read them without writing to them. Test repeated syncs, unavailable mounts and duplicate invocations. Imported runs are unique by project, source and external ID. Removing a location keeps imported history.
- Use synthetic fixtures or disposable DuckDB projects. Opening a project can execute its dbt binary and load its environment. Only use real projects, credentials or warehouse targets when the user explicitly authorizes that scope. Even previews can incur costs.
- Follow [SECURITY.md](SECURITY.md). Keep credentials, personal paths, real profiles, raw logs and warehouse data out of patches, screenshots and reports. Inspect generated fixtures, including Parquet metadata, before adding them.

## Verify the change

Start with a focused regression test. Use the relevant checks below before handing off. Run both sets for changes to the desktop API.

| Change | Working directory | Checks |
| --- | --- | --- |
| Frontend | Repository root | `npm test`, `npm run check`, `npm run build` |
| Rust | `src-tauri/` | `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` |
| Packaging or startup | Repository root | `npm run tauri build -- --debug --no-bundle`, then launch the binary |
| Documentation only | Repository root | Check links, paths and commands against the checkout and review the diff |

For UI changes, exercise the affected flow in the browser. For example, set `localStorage.setItem('loupe.mock.locations', 'none')` and reload to check the empty run sources state. Remove the key and reload afterward. Verify native behavior separately when changing IPC, filesystem access or process execution.

On Unix, `cargo test --locked --test fake_dbt` from `src-tauri/` exercises the backend without a real dbt installation. Read [real_dbt.rs](src-tauri/tests/real_dbt.rs) before opting into individual ignored tests. Some run builds in an existing project.

Review the final diff with `git diff --check` and inspect new files. Summarize the behavior changed, checks run, and anything left unverified. See [CONTRIBUTING.md](CONTRIBUTING.md) for pull request guidance.

## Commit messages

Follow Conventional Commits for every commit. Use `type: description` or `type(scope): description`, for example `fix(runs): warn when a mounted folder is unavailable`. Mark breaking changes with `!` before the colon or a `BREAKING CHANGE:` footer.
