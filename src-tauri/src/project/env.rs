//! The project's uv environment, `.env` and dbt version (spec §2.2 to §2.4).

use crate::types::DbtInfo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Folders searched for `pyproject.toml` and `.env`: the project folder upward to the git repo
/// root (inclusive). When the project is not inside a git repo, only the project folder.
pub fn search_dirs(project: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut cur = Some(project);
    while let Some(d) = cur {
        dirs.push(d.to_path_buf());
        if d.join(".git").exists() {
            return dirs;
        }
        cur = d.parent();
    }
    vec![project.to_path_buf()]
}

/// An executable's file name: `dbt` on Unix, `dbt.exe` on Windows.
pub fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// A console script in the uv environment at `root`. uv lays a Windows venv out as
/// `Scripts\<name>.exe`, not `bin/<name>`.
pub fn venv_bin(root: &Path, name: &str) -> PathBuf {
    let dir = if cfg!(windows) { "Scripts" } else { "bin" };
    root.join(".venv").join(dir).join(exe_name(name))
}

#[derive(Debug, Clone)]
pub struct Environment {
    /// The folder holding `pyproject.toml`, when found.
    pub env_root: Option<PathBuf>,
    /// `<env root>/.venv/bin/dbt` (`.venv\Scripts\dbt.exe` on Windows), or the project folder's
    /// when there is no env root.
    pub dbt_path: PathBuf,
    /// What dbt gets on top of the process environment: the first `.env` found, then loupe's
    /// overrides (`with_overrides`) on top of that.
    pub dotenv: Vec<(String, String)>,
    /// The `.env` file the values came from.
    pub dotenv_path: Option<PathBuf>,
}

impl Environment {
    pub fn find(project: &Path) -> Self {
        let dirs = search_dirs(project);
        let env_root = dirs
            .iter()
            .find(|d| d.join("pyproject.toml").is_file())
            .cloned();
        let dbt_path = venv_bin(env_root.as_deref().unwrap_or(project), "dbt");
        let dotenv_path = dirs.iter().map(|d| d.join(".env")).find(|p| p.is_file());
        let dotenv = dotenv_path.as_deref().map(read_dotenv).unwrap_or_default();
        Self {
            env_root,
            dbt_path,
            dotenv,
            dotenv_path,
        }
    }

    /// The project's overrides on top of `.env` (spec: env overrides). Loader keys are refused
    /// here too, like in `.env`.
    pub fn with_overrides(mut self, overrides: &[(String, String)]) -> Self {
        for (k, v) in overrides.iter().filter(|(k, _)| !loader_key(k)) {
            self.dotenv.retain(|(d, _)| d != k);
            self.dotenv.push((k.clone(), v.clone()));
        }
        self
    }

    /// Changes whenever a value dbt gets on top of the process environment changes.
    pub fn fingerprint(&self) -> String {
        let mut kv: Vec<String> = self
            .dotenv
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        kv.sort();
        kv.join("\n")
    }

    /// Process environment with `.env` values on top.
    pub fn merged(&self) -> HashMap<String, String> {
        let mut m: HashMap<String, String> = std::env::vars().collect();
        m.extend(self.dotenv.iter().cloned());
        m
    }

    pub fn dbt_found(&self) -> bool {
        self.dbt_path.is_file()
    }

    pub fn dbt_mtime(&self) -> Option<i64> {
        let t = std::fs::metadata(&self.dbt_path).ok()?.modified().ok()?;
        Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
    }

    /// The problem text when dbt is missing, written for the user.
    pub fn missing_problem(&self, project: &Path) -> String {
        match &self.env_root {
            Some(root) => format!(
                "dbt not found at {}. Run `uv sync` in {}.",
                self.dbt_path.display(),
                root.display()
            ),
            None => format!(
                "dbt not found at {}. No pyproject.toml was found from {} up to the repository root. \
                 Set up a uv project with dbt and run `uv sync`.",
                self.dbt_path.display(),
                project.display()
            ),
        }
    }
}

/// Keys that make the dynamic loader inject code into dbt; never taken from a project's `.env`.
pub fn loader_key(key: &str) -> bool {
    key.starts_with("DYLD_") || key.starts_with("LD_")
}

fn read_dotenv(path: &Path) -> Vec<(String, String)> {
    match dotenvy::from_path_iter(path) {
        Ok(it) => it.flatten().filter(|(k, _)| !loader_key(k)).collect(),
        Err(_) => vec![],
    }
}

/// Parses `dbt --version` output into (version, flavour).
/// `dbt-oss 2.0.15` is oss; `dbt 2.1.0` and `dbt-fusion 2.0.0-preview.218` are full.
/// dbt-core 1.x prints `Core: - installed: 1.8.0`, which gives flavour "unknown".
pub fn parse_version(output: &str) -> Option<(String, String)> {
    for line in output.lines() {
        let mut toks = line.split_whitespace();
        let (Some(first), Some(second)) = (toks.next(), toks.next()) else {
            continue;
        };
        if !second.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let flavour = match first {
            "dbt-oss" => "oss",
            "dbt" | "dbt-fusion" => "full",
            _ => continue,
        };
        return Some((second.to_string(), flavour.to_string()));
    }
    // dbt-core 1.x
    output
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("- installed:")
                .map(|v| v.trim().to_string())
        })
        .map(|v| (v, "unknown".to_string()))
}

pub fn major(version: &str) -> Option<u32> {
    version.split(['.', '-']).next()?.parse().ok()
}

/// Builds the DbtInfo shown for a project.
/// `version_output` is `dbt --version`'s output, or the error from running it.
pub fn dbt_info(
    env: &Environment,
    project: &Path,
    version_output: Option<Result<String, String>>,
) -> DbtInfo {
    let path = env.dbt_path.display().to_string();
    if !env.dbt_found() {
        return DbtInfo {
            found: false,
            path,
            version: None,
            flavour: "unknown".into(),
            problem: Some(env.missing_problem(project)),
        };
    }
    match version_output {
        None => DbtInfo {
            found: true,
            path,
            version: None,
            flavour: "unknown".into(),
            problem: None,
        },
        Some(Err(e)) => DbtInfo {
            found: true,
            path,
            version: None,
            flavour: "unknown".into(),
            problem: Some(format!(
                "dbt at {} did not report its version: {e}",
                env.dbt_path.display()
            )),
        },
        Some(Ok(out)) => match parse_version(&out) {
            Some((v, flavour)) => {
                let problem = (major(&v).unwrap_or(0) < 2).then(|| {
                    format!(
                        "loupe needs dbt v2. Found dbt {v} at {}.",
                        env.dbt_path.display()
                    )
                });
                DbtInfo {
                    found: true,
                    path,
                    version: Some(v),
                    flavour,
                    problem,
                }
            }
            None => DbtInfo {
                found: true,
                path,
                version: None,
                flavour: "unknown".into(),
                problem: Some(format!(
                    "Could not read the dbt version from `dbt --version` at {}.",
                    env.dbt_path.display()
                )),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn versions() {
        assert_eq!(
            parse_version("dbt-oss 2.0.15\n"),
            Some(("2.0.15".into(), "oss".into()))
        );
        assert_eq!(
            parse_version("dbt 2.1.0"),
            Some(("2.1.0".into(), "full".into()))
        );
        assert_eq!(
            parse_version("dbt-fusion 2.0.0-preview.218"),
            Some(("2.0.0-preview.218".into(), "full".into()))
        );
        let core = "Core:\n  - installed: 1.8.0\n  - latest:    1.9.0\n";
        assert_eq!(
            parse_version(core),
            Some(("1.8.0".into(), "unknown".into()))
        );
        assert_eq!(parse_version("nonsense"), None);
    }

    #[test]
    fn env_root_walks_up_to_git_root_and_stops() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        // outside/pyproject.toml must not be found: the repo root is outside/repo
        fs::create_dir_all(r.join("outside/repo/.git")).unwrap();
        fs::create_dir_all(r.join("outside/repo/analytics/dbt")).unwrap();
        fs::write(r.join("outside/pyproject.toml"), "").unwrap();
        let proj = r.join("outside/repo/analytics/dbt");
        let e = Environment::find(&proj);
        assert_eq!(e.env_root, None);
        assert_eq!(e.dbt_path, venv_bin(&proj, "dbt"));

        fs::write(r.join("outside/repo/pyproject.toml"), "").unwrap();
        fs::write(r.join("outside/repo/.env"), "FOO=from_env\n").unwrap();
        let e = Environment::find(&proj);
        assert_eq!(e.env_root, Some(r.join("outside/repo")));
        assert_eq!(e.dbt_path, venv_bin(&r.join("outside/repo"), "dbt"));
        assert_eq!(e.dotenv, vec![("FOO".to_string(), "from_env".to_string())]);
    }

    #[test]
    fn not_in_repo_checks_only_project_folder() {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("p");
        fs::create_dir_all(&proj).unwrap();
        fs::write(t.path().join("pyproject.toml"), "").unwrap();
        assert_eq!(search_dirs(&proj), vec![proj.clone()]);
        assert_eq!(Environment::find(&proj).env_root, None);
    }

    #[test]
    fn dotenv_overrides_process_env() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(".env"), "HOME=/from/dotenv\n").unwrap();
        let e = Environment::find(t.path());
        assert_eq!(e.merged()["HOME"], "/from/dotenv");
    }

    #[test]
    fn dotenv_drops_loader_variables() {
        let t = tempfile::tempdir().unwrap();
        fs::write(
            t.path().join(".env"),
            "DYLD_INSERT_LIBRARIES=/tmp/x.dylib\nLD_PRELOAD=/tmp/x.so\nLD_LIBRARY_PATH=/tmp\nKEEP=1\n",
        )
        .unwrap();
        let e = Environment::find(t.path());
        assert_eq!(e.dotenv, vec![("KEEP".to_string(), "1".to_string())]);
    }

    #[test]
    fn missing_dbt_problem_text() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("pyproject.toml"), "").unwrap();
        let e = Environment::find(t.path());
        let info = dbt_info(&e, t.path(), None);
        assert!(!info.found);
        let p = info.problem.unwrap();
        assert!(p.starts_with("dbt not found at "), "{p}");
        assert!(p.contains("Run `uv sync` in"), "{p}");
    }

    #[test]
    fn old_dbt_needs_v2() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(venv_bin(t.path(), "dbt").parent().unwrap()).unwrap();
        fs::write(venv_bin(t.path(), "dbt"), "").unwrap();
        let e = Environment::find(t.path());
        let info = dbt_info(&e, t.path(), Some(Ok("Core:\n  - installed: 1.8.0".into())));
        assert!(info.problem.unwrap().starts_with("loupe needs dbt v2"));
        let info = dbt_info(&e, t.path(), Some(Ok("dbt-oss 2.0.15".into())));
        assert_eq!(info.problem, None);
        assert_eq!(info.flavour, "oss");
    }
}
