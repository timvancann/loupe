//! Projects: discovery, uv environment, `.env`, profiles (spec §2).

pub mod discover;
pub mod env;
pub mod env_vars;
pub mod files;
pub mod profiles;
pub mod score;

use serde_yaml_ng::Value;
use std::path::{Path, PathBuf};

/// The parts of `dbt_project.yml` loupe uses.
#[derive(Debug, Clone)]
pub struct DbtProjectFile {
    pub name: String,
    pub profile: Option<String>,
    /// model-, seed-, macro-, snapshot-, test- and analysis-paths, with dbt's defaults.
    pub source_paths: Vec<String>,
    pub target_path: String,
}

impl DbtProjectFile {
    pub fn read(project: &Path) -> Result<Self, String> {
        let path = project.join("dbt_project.yml");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("Could not read {}: {e}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let v: Value = serde_yaml_ng::from_str(text).map_err(|e| e.to_string())?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let list = |k: &str, default: &str| -> Vec<String> {
            match v.get(k) {
                Some(Value::Sequence(items)) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                Some(Value::String(one)) => vec![one.clone()],
                _ => vec![default.to_string()],
            }
        };
        let mut source_paths = Vec::new();
        for (k, d) in [
            ("model-paths", "models"),
            ("seed-paths", "seeds"),
            ("macro-paths", "macros"),
            ("snapshot-paths", "snapshots"),
            ("test-paths", "tests"),
            ("analysis-paths", "analyses"),
        ] {
            source_paths.extend(list(k, d));
        }
        Ok(Self {
            name: s("name").unwrap_or_else(|| "dbt project".into()),
            profile: s("profile"),
            source_paths,
            target_path: s("target-path").unwrap_or_else(|| "target".into()),
        })
    }

    pub fn target_dir(&self, project: &Path) -> PathBuf {
        project.join(&self.target_path)
    }
}

/// Selector names from a project's selectors.yml (`selectors: [{name: ...}]`).
pub fn selector_names(text: &str) -> Vec<String> {
    let Ok(v) = serde_yaml_ng::from_str::<Value>(text) else {
        return vec![];
    };
    match v.get("selectors") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_string))
            .collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_yml_names() {
        let t = "selectors:\n  - name: nightly\n    definition: {method: tag, value: nightly}\n  - name: marts\n    definition: 'path:models/marts'\n";
        assert_eq!(selector_names(t), vec!["nightly", "marts"]);
        assert!(selector_names("nope: [").is_empty());
        assert!(selector_names("other: 1").is_empty());
    }

    #[test]
    fn defaults_and_overrides() {
        let p = DbtProjectFile::parse("name: shop\nprofile: shop\nmodel-paths: [src]\n").unwrap();
        assert_eq!(p.name, "shop");
        assert_eq!(p.source_paths[0], "src");
        assert!(p.source_paths.contains(&"seeds".to_string()));
        assert!(p.source_paths.contains(&"macros".to_string()));
        assert_eq!(p.target_path, "target");
    }
}
