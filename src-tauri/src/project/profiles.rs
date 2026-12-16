//! Targets from profiles.yml (spec §2.5, ruling 14).

use serde_yaml_ng::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    pub targets: Vec<String>,
    /// None when absent or when it is Jinja loupe can't resolve.
    pub default_target: Option<String>,
    /// target name -> adapter type
    pub adapters: HashMap<String, String>,
}

/// Where profiles.yml is read from: `DBT_PROFILES_DIR` (environment or `.env`), then the project
/// folder, then `~/.dbt/`.
pub fn profiles_path(project: &Path, env: &HashMap<String, String>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(d) = env.get("DBT_PROFILES_DIR").filter(|d| !d.is_empty()) {
        let d = PathBuf::from(d);
        candidates.push(if d.is_absolute() { d } else { project.join(d) }.join("profiles.yml"));
    }
    candidates.push(project.join("profiles.yml"));
    // Windows has no HOME as a rule; dbt finds `~` through USERPROFILE there
    let home = env
        .get("HOME")
        .or_else(|| cfg!(windows).then(|| env.get("USERPROFILE")).flatten());
    if let Some(home) = home {
        candidates.push(PathBuf::from(home).join(".dbt/profiles.yml"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn load(project: &Path, profile_name: &str, env: &HashMap<String, String>) -> Option<Profile> {
    let text = std::fs::read_to_string(profiles_path(project, env)?).ok()?;
    parse(&text, profile_name, env)
}

pub fn parse(text: &str, profile_name: &str, env: &HashMap<String, String>) -> Option<Profile> {
    let root: Value = serde_yaml_ng::from_str(text).ok()?;
    let profile = root.get(profile_name)?;
    let mut out = Profile::default();
    if let Some(outputs) = profile.get("outputs").and_then(Value::as_mapping) {
        for (k, v) in outputs {
            let Some(name) = k.as_str() else { continue };
            out.targets.push(name.to_string());
            if let Some(t) = v.get("type").and_then(Value::as_str) {
                out.adapters.insert(name.to_string(), t.to_string());
            }
        }
    }
    out.default_target = profile
        .get("target")
        .and_then(Value::as_str)
        .and_then(|t| resolve(t, env));
    Some(out)
}

/// A plain value as-is; `{{ env_var('X') }}` or `{{ env_var('X', 'default') }}` resolved;
/// any other Jinja is unknown.
fn resolve(value: &str, env: &HashMap<String, String>) -> Option<String> {
    let v = value.trim();
    if !v.contains("{{") {
        return Some(v.to_string());
    }
    let inner = v.strip_prefix("{{")?.strip_suffix("}}")?.trim();
    let args = inner
        .strip_prefix("env_var")?
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?;
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    let unquote = |s: &str| -> Option<String> {
        let s = s.trim();
        let q = s.chars().next()?;
        (q == '\'' || q == '"').then_some(())?;
        Some(s.strip_prefix(q)?.strip_suffix(q)?.to_string())
    };
    match parts.as_slice() {
        [name] => env.get(&unquote(name)?).cloned(),
        [name, default] => Some(
            env.get(&unquote(name)?)
                .cloned()
                .unwrap_or(unquote(default)?),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YML: &str = "
config:
  send_anonymous_usage_stats: false
shop:
  target: dev
  outputs:
    dev: {type: duckdb, path: x.duckdb}
    prod: {type: snowflake}
other:
  target: \"{{ env_var('DBT_TARGET', 'ci') }}\"
  outputs:
    ci: {type: duckdb}
";

    #[test]
    fn targets_and_default() {
        let env = HashMap::new();
        let p = parse(YML, "shop", &env).unwrap();
        assert_eq!(p.targets, vec!["dev", "prod"]);
        assert_eq!(p.default_target.as_deref(), Some("dev"));
        assert_eq!(p.adapters["prod"], "snowflake");
        assert!(parse(YML, "missing", &env).is_none());
    }

    #[test]
    fn jinja_default_target() {
        let mut env = HashMap::new();
        assert_eq!(
            parse(YML, "other", &env).unwrap().default_target.as_deref(),
            Some("ci")
        );
        env.insert("DBT_TARGET".into(), "prod".into());
        assert_eq!(
            parse(YML, "other", &env).unwrap().default_target.as_deref(),
            Some("prod")
        );
        assert_eq!(resolve("{{ target_name() }}", &env), None);
        assert_eq!(
            resolve("{{ env_var(\"DBT_TARGET\") }}", &env).as_deref(),
            Some("prod")
        );
    }

    #[test]
    fn profiles_dir_env_wins() {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("p");
        let custom = t.path().join("custom");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(proj.join("profiles.yml"), "").unwrap();
        std::fs::write(custom.join("profiles.yml"), "").unwrap();
        let mut env = HashMap::new();
        assert_eq!(profiles_path(&proj, &env), Some(proj.join("profiles.yml")));
        env.insert("DBT_PROFILES_DIR".into(), custom.display().to_string());
        assert_eq!(
            profiles_path(&proj, &env),
            Some(custom.join("profiles.yml"))
        );
    }
}
