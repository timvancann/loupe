# Security

## Report a vulnerability

On GitHub, open the repository's **Security** tab and choose **Report a vulnerability** if available. If private reporting is unavailable, ask the maintainer for a private channel in a new issue. Keep that request generic and omit all vulnerability details.

In the private report, include the affected commit or version, OS, impact and minimal reproduction steps using synthetic data. Never include live credentials, raw dbt profiles, production logs, database files or customer data. If a credential was exposed, revoke or rotate it immediately.

## Protect your data

- Open only trusted folders. Loupe can execute a project's local dbt binary and load variables from a nearby `.env` file. Review project code, dependencies and the selected target before running commands.
- Use a least-privilege development role. Builds can change warehouse data, and previews and comparisons can incur query costs.
- Treat Loupe's local app data and cache as sensitive. The SQLite database stores environment overrides in plain text and may contain SQL, run logs and local paths. Masking a value in the UI does not encrypt it. Keep credentials in your usual secret manager.
- Inspect screenshots, logs and dbt artifacts before sharing them. Even a successful run can reveal account names, schema names, compiled SQL and file paths.
