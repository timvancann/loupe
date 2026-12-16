//! The environment variables a project reads (`env_var('NAME', 'default')` in its SQL and YAML)
//! and where each value comes from: a loupe override, the `.env`, loupe's process environment or
//! the call's default.

use super::files::is_secret_key;
use crate::types::{EnvSource, EnvState, EnvVar};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Files that read a variable, kept per variable.
const MAX_FILES: usize = 5;
/// Larger files are not scanned.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// A default in an `env_var()` call.
#[derive(Debug, Clone, PartialEq)]
pub enum Fallback {
    /// `env_var('X', 'dev')`
    Literal(String),
    /// `env_var('X', target.database)`: Jinja dbt evaluates, kept as written.
    Expr(String),
}

/// Each `env_var('NAME')` or `env_var("NAME", default)` in `text`: the name and its default.
/// Calls with a computed name are skipped.
pub fn scan_text(text: &str) -> Vec<(String, Option<Fallback>)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("env_var") {
        let before = &text[..text.len() - rest.len() + i];
        rest = &rest[i + "env_var".len()..];
        if before.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(args) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let Some((name, after)) = quoted(args.trim_start()) else {
            continue;
        };
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let default = after.trim_start().strip_prefix(',').and_then(|a| {
            let a = a.trim_start();
            match quoted(a) {
                Some((d, _)) => Some(Fallback::Literal(d.to_string())),
                None => {
                    let e = a[..a.find(')').unwrap_or(a.len())].trim();
                    (!e.is_empty() && e.len() <= 80).then(|| Fallback::Expr(e.to_string()))
                }
            }
        });
        out.push((name.to_string(), default));
    }
    out
}

/// A string literal at the start of `s` and what follows it.
fn quoted(s: &str) -> Option<(&str, &str)> {
    let q = s.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let body = &s[1..];
    let end = body.find(q)?;
    Some((&body[..end], &body[end + 1..]))
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct EnvRef {
    /// The first literal default.
    pub default: Option<String>,
    /// The first expression default, e.g. `target.database`.
    pub fallback: Option<String>,
    pub files: Vec<String>,
    pub uses: u32,
}

/// The variables read by `files` (paths relative to `root` in the result).
pub fn scan_files(root: &Path, files: &[PathBuf]) -> BTreeMap<String, EnvRef> {
    let mut out: BTreeMap<String, EnvRef> = BTreeMap::new();
    for f in files {
        if std::fs::metadata(f)
            .map(|m| m.len() > MAX_FILE_BYTES)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let rel = crate::util::slash_path(f.strip_prefix(root).unwrap_or(f));
        for (name, default) in scan_text(&text) {
            let r = out.entry(name).or_default();
            r.uses += 1;
            match default {
                Some(Fallback::Literal(d)) if r.default.is_none() => r.default = Some(d),
                Some(Fallback::Expr(e)) if r.fallback.is_none() => r.fallback = Some(e),
                _ => {}
            }
            if r.files.len() < MAX_FILES && !r.files.contains(&rel) {
                r.files.push(rel.clone());
            }
        }
    }
    out
}

/// The files dbt reads env vars from: `dbt_project.yml`, `selectors.yml`, `packages.yml`, the
/// profiles file, and every `.sql`, `.yml`, `.yaml` and `.py` under the source folders.
pub fn project_files(
    project: &Path,
    source_paths: &[String],
    profiles: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        "dbt_project.yml",
        "selectors.yml",
        "packages.yml",
        "dependencies.yml",
    ]
    .iter()
    .map(|n| project.join(n))
    .filter(|p| p.is_file())
    .collect();
    if let Some(p) = profiles {
        out.push(p.to_path_buf());
    }
    for sp in source_paths {
        let walker = walkdir::WalkDir::new(project.join(sp))
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for e in walker.flatten() {
            let ext = e.path().extension().and_then(|x| x.to_str());
            if e.file_type().is_file() && matches!(ext, Some("sql" | "yml" | "yaml" | "py")) {
                out.push(e.into_path());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// What each variable resolves to. `dotenv` is the `.env` alone, `overrides` loupe's, `process`
/// loupe's own environment. Overrides for names the project no longer reads are listed too.
pub fn resolve(
    refs: &BTreeMap<String, EnvRef>,
    dotenv: &[(String, String)],
    overrides: &[(String, String)],
    process: &HashMap<String, String>,
    dotenv_path: Option<String>,
) -> EnvState {
    let dot: HashMap<&str, &str> = dotenv
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let ov: HashMap<&str, &str> = overrides
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut names: Vec<&str> = refs.keys().map(String::as_str).collect();
    names.extend(ov.keys().filter(|k| !refs.contains_key(**k)));
    let mut vars: Vec<EnvVar> = names
        .into_iter()
        .map(|name| {
            let r = refs.get(name).cloned().unwrap_or_default();
            let secret = is_secret_key(name);
            let (base_source, base) = if let Some(v) = dot.get(name) {
                (EnvSource::Dotenv, Some(v.to_string()))
            } else if let Some(v) = process.get(name) {
                (EnvSource::Process, Some(v.clone()))
            } else if let Some(d) = &r.default {
                (EnvSource::Default, Some(d.clone()))
            } else {
                (EnvSource::Unset, None)
            };
            let (source, value) = match ov.get(name) {
                Some(v) => (EnvSource::Override, Some(v.to_string())),
                None => (base_source, base.clone()),
            };
            let shown = |v: Option<String>| if secret { None } else { v };
            EnvVar {
                name: name.to_string(),
                secret,
                source,
                value: shown(value),
                base_source,
                base_value: shown(base),
                default: shown(r.default.clone()),
                fallback: r.fallback,
                files: r.files,
                uses: r.uses,
            }
        })
        .collect();
    vars.sort_by(|a, b| {
        (b.source == EnvSource::Override)
            .cmp(&(a.source == EnvSource::Override))
            .then_with(|| a.name.cmp(&b.name))
    });
    EnvState {
        vars,
        dotenv_path,
        overrides: overrides.len() as u32,
    }
}

/// The value dbt gets for `name`, secret or not (for an explicit reveal).
pub fn effective(
    name: &str,
    refs: &BTreeMap<String, EnvRef>,
    dotenv: &[(String, String)],
    overrides: &[(String, String)],
    process: &HashMap<String, String>,
) -> Option<String> {
    let find = |l: &[(String, String)]| l.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    find(overrides)
        .or_else(|| find(dotenv))
        .or_else(|| process.get(name).cloned())
        .or_else(|| refs.get(name).and_then(|r| r.default.clone()))
}

/// A name an override may use: letters, digits and `_`, not starting with a digit.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_calls_and_literal_defaults() {
        let t = r#"
            database: "{{ env_var('DBT_SOURCE_DB', target.database) }}"
            schema: "{{ env_var( "SCHEMA" , 'dev_sample' ) }}"
            {{ env_var('A') }} {{ my_env_var('NOT_ME') }} {{ env_var(name) }} {{ env_var('bad name') }}
        "#;
        assert_eq!(
            scan_text(t),
            vec![
                (
                    "DBT_SOURCE_DB".to_string(),
                    Some(Fallback::Expr("target.database".into()))
                ),
                (
                    "SCHEMA".to_string(),
                    Some(Fallback::Literal("dev_sample".into()))
                ),
                ("A".to_string(), None),
            ]
        );
    }

    #[test]
    fn scans_a_project_folder() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        std::fs::create_dir_all(p.join("models/a")).unwrap();
        std::fs::create_dir_all(p.join("models/.hidden")).unwrap();
        std::fs::write(
            p.join("dbt_project.yml"),
            "vars: {x: \"{{ env_var('X', '1') }}\"}",
        )
        .unwrap();
        std::fs::write(
            p.join("models/a/m.sql"),
            "select '{{ env_var(\"X\") }}', '{{ env_var(\"Y\") }}'",
        )
        .unwrap();
        std::fs::write(p.join("models/.hidden/h.sql"), "{{ env_var('HIDDEN') }}").unwrap();
        std::fs::write(p.join("models/a/notes.md"), "{{ env_var('MD') }}").unwrap();
        let files = project_files(p, &["models".into(), "macros".into()], None);
        let refs = scan_files(p, &files);
        assert_eq!(refs.keys().collect::<Vec<_>>(), vec!["X", "Y"]);
        let x = &refs["X"];
        assert_eq!(x.uses, 2);
        assert_eq!(x.default.as_deref(), Some("1"));
        assert_eq!(x.files, vec!["dbt_project.yml", "models/a/m.sql"]);
    }

    #[test]
    fn resolves_by_precedence_and_hides_secrets() {
        let mut refs = BTreeMap::new();
        for (n, d) in [
            ("DB", None),
            ("SCHEMA", Some("dev")),
            ("SNOWFLAKE_PASSWORD", None),
            ("NOTHING", None),
            ("FROM_SHELL", None),
        ] {
            refs.insert(
                n.to_string(),
                EnvRef {
                    default: d.map(Into::into),
                    fallback: (n == "NOTHING").then(|| "target.database".into()),
                    files: vec!["m.sql".into()],
                    uses: 1,
                },
            );
        }
        let dot = vec![
            ("DB".to_string(), "DEV_DB".to_string()),
            ("SNOWFLAKE_PASSWORD".into(), "hunter2".into()),
        ];
        let ov = vec![
            ("DB".to_string(), "PROD_DB".to_string()),
            ("GONE".into(), "x".into()),
        ];
        let process: HashMap<String, String> =
            [("FROM_SHELL".to_string(), "sh".to_string())].into();
        let s = resolve(&refs, &dot, &ov, &process, Some("/p/.env".into()));
        assert_eq!(s.overrides, 2);
        let names: Vec<&str> = s.vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "DB",
                "GONE",
                "FROM_SHELL",
                "NOTHING",
                "SCHEMA",
                "SNOWFLAKE_PASSWORD"
            ]
        );
        let get = |n: &str| s.vars.iter().find(|v| v.name == n).unwrap();
        let db = get("DB");
        assert_eq!(
            (db.source, db.value.as_deref()),
            (EnvSource::Override, Some("PROD_DB"))
        );
        assert_eq!(
            (db.base_source, db.base_value.as_deref()),
            (EnvSource::Dotenv, Some("DEV_DB"))
        );
        assert_eq!(get("GONE").uses, 0);
        assert_eq!(get("FROM_SHELL").source, EnvSource::Process);
        assert_eq!(get("SCHEMA").source, EnvSource::Default);
        assert_eq!(get("NOTHING").source, EnvSource::Unset);
        assert_eq!(get("NOTHING").fallback.as_deref(), Some("target.database"));
        let pw = get("SNOWFLAKE_PASSWORD");
        assert!(pw.secret);
        assert_eq!((pw.source, pw.value.as_deref()), (EnvSource::Dotenv, None));
        assert_eq!(
            effective("SNOWFLAKE_PASSWORD", &refs, &dot, &ov, &process).as_deref(),
            Some("hunter2")
        );
        assert_eq!(
            effective("DB", &refs, &dot, &ov, &process).as_deref(),
            Some("PROD_DB")
        );
        assert_eq!(
            effective("SCHEMA", &refs, &dot, &ov, &process).as_deref(),
            Some("dev")
        );
    }

    #[test]
    fn names() {
        assert!(valid_name("DBT_X_1"));
        assert!(!valid_name("1X"));
        assert!(!valid_name("A-B"));
        assert!(!valid_name(""));
    }
}
