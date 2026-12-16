//! dbt-score (github.com/PicnicSupermarket/dbt-score): whether a project declares it, and
//! reading its JSON report. Running it lives in `core.rs`.

use super::env::Environment;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A project declares dbt-score when its pyproject.toml has a `[tool.dbt-score]` table and the
/// binary sits next to dbt in the uv `.venv`.
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    pub binary: PathBuf,
    pub fail_project_under: Option<f64>,
    pub fail_any_item_under: Option<f64>,
}

pub fn detect(env: &Environment) -> Option<Declaration> {
    let root = env.env_root.as_ref()?;
    let text = std::fs::read_to_string(root.join("pyproject.toml")).ok()?;
    let (fail_project_under, fail_any_item_under) = parse_pyproject(&text)?;
    let binary = env.dbt_path.with_file_name(crate::project::env::exe_name("dbt-score"));
    binary.is_file().then_some(Declaration {
        binary,
        fail_project_under,
        fail_any_item_under,
    })
}

/// `Some((fail_project_under, fail_any_item_under))` when `[tool.dbt-score]` is present.
pub fn parse_pyproject(text: &str) -> Option<(Option<f64>, Option<f64>)> {
    let t: toml::Table = text.parse().ok()?;
    let cfg = t.get("tool")?.get("dbt-score")?.as_table()?;
    let num = |k: &str| {
        cfg.get(k)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
    };
    Some((num("fail_project_under"), num("fail_any_item_under")))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Report {
    pub project: ProjectScore,
    #[serde(default)]
    pub evaluables: BTreeMap<String, Evaluable>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectScore {
    pub score: f64,
    #[serde(default = "yes")]
    pub pass: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Evaluable {
    pub score: f64,
    #[serde(default = "yes")]
    pub pass: bool,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub results: BTreeMap<String, RuleResult>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RuleResult {
    /// OK, WARN, ERR, ... Any word other than OK is a finding.
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

fn yes() -> bool {
    true
}

impl RuleResult {
    pub fn word(&self) -> String {
        self.result
            .clone()
            .unwrap_or_else(|| "ERR".into())
            .to_uppercase()
    }
    pub fn failing(&self) -> bool {
        self.word() != "OK"
    }
    /// The rule itself raised (dbt-score reports that as ERR).
    pub fn errored(&self) -> bool {
        matches!(self.word().as_str(), "ERR" | "ERROR")
    }
}

impl Evaluable {
    /// Under `fail_any_item_under`, or dbt-score says it doesn't pass.
    pub fn failing(&self, fail_any_item_under: Option<f64>) -> bool {
        !self.pass || fail_any_item_under.is_some_and(|t| self.score < t)
    }
}

/// Reads dbt-score's stdout whatever its exit code (it exits non-zero when a threshold fails
/// but still prints the report). Err carries stderr's last lines when stdout isn't the report.
pub fn parse_output(stdout: &str, stderr: &[String]) -> Result<Report, String> {
    // Tolerate stray lines before the JSON object.
    let start = stdout.find('{').unwrap_or(0);
    serde_json::from_str::<Report>(&stdout[start..]).map_err(|_| {
        let tail: Vec<&str> = stderr
            .iter()
            .map(|s| s.trim_end())
            .filter(|s| !s.is_empty())
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if tail.is_empty() {
            "dbt-score printed no report.".to_string()
        } else {
            format!("dbt-score failed.\n{}", tail.join("\n"))
        }
    })
}

/// A rule's display name: the last dotted segment of its id.
pub fn rule_name(id: &str) -> &str {
    id.rsplit('.').next().unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::env::venv_bin;
    use std::fs;

    const REPORT: &str = r#"{"project": {"score": 9.9973, "badge": "🥈", "pass": true},
 "evaluables": {
  "model.p.d_x": {"score": 10.0, "badge": "🥇", "pass": true, "type": "model",
   "results": {"rules.models.naming": {"result": "OK", "severity": "high", "message": null}}},
  "exposure.p.e": {"score": 6.5, "badge": "🥉", "pass": false, "type": "exposure",
   "results": {"rules.exposures.has_owner": {"result": "WARN", "severity": "low", "message": "no owner"},
               "rules.exposures.boom": {"result": "ERR", "severity": "medium", "message": "KeyError"}}}}}"#;

    #[test]
    fn parses_the_report() {
        let r = parse_output(REPORT, &[]).unwrap();
        assert!((r.project.score - 9.9973).abs() < 1e-9);
        assert!(r.project.pass);
        assert_eq!(r.evaluables.len(), 2);
        let e = &r.evaluables["exposure.p.e"];
        assert!(!e.pass);
        assert_eq!(e.kind.as_deref(), Some("exposure"));
        let warn = &e.results["rules.exposures.has_owner"];
        assert!(warn.failing() && !warn.errored());
        assert!(e.results["rules.exposures.boom"].errored());
        assert!(!r.evaluables["model.p.d_x"].results["rules.models.naming"].failing());
    }

    #[test]
    fn non_zero_exit_with_valid_json_still_parses() {
        // A failed threshold: dbt-score exits 1 and says so on stderr, the report is intact.
        let stderr = vec!["Error: project score too low, fail_project_under: 9.9".to_string()];
        let r = parse_output(&format!("{REPORT}\n"), &stderr).unwrap();
        assert_eq!(r.evaluables.len(), 2);
    }

    #[test]
    fn invalid_json_reports_stderr_tail() {
        let stderr: Vec<String> = (1..=12).map(|i| format!("line {i}")).collect();
        let e = parse_output("Traceback (most", &stderr).unwrap_err();
        assert!(e.starts_with("dbt-score failed."), "{e}");
        assert!(
            e.contains("line 12") && e.contains("line 5") && !e.contains("line 4\n"),
            "{e}"
        );
        assert_eq!(
            parse_output("", &[]).unwrap_err(),
            "dbt-score printed no report."
        );
    }

    #[test]
    fn unknown_result_words_count_as_findings() {
        let r: RuleResult =
            serde_json::from_str(r#"{"result": "skip", "severity": null, "message": null}"#)
                .unwrap();
        assert!(r.failing());
        let e: Evaluable = serde_json::from_str(r#"{"score": 8.0, "pass": true}"#).unwrap();
        assert!(e.failing(Some(9.0)));
        assert!(!e.failing(Some(8.0)));
        assert!(!e.failing(None));
    }

    #[test]
    fn rule_names() {
        assert_eq!(rule_name("dbt_score_rules.models.l4_naming"), "l4_naming");
        assert_eq!(rule_name("plain"), "plain");
    }

    #[test]
    fn pyproject_thresholds() {
        let t = "[tool.dbt-score]\nrule_namespaces = [\"x\"]\nfail_any_item_under = 9\nfail_project_under = 8.5\n";
        assert_eq!(parse_pyproject(t), Some((Some(8.5), Some(9.0))));
        assert_eq!(parse_pyproject("[tool.dbt-score]\n"), Some((None, None)));
        assert_eq!(parse_pyproject("[tool.ruff]\nline-length = 1\n"), None);
        assert_eq!(parse_pyproject("not toml ["), None);
    }

    #[test]
    fn detection_needs_table_and_binary() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        fs::write(
            p.join("pyproject.toml"),
            "[tool.dbt-score]\nfail_project_under = 9\n",
        )
        .unwrap();
        assert_eq!(detect(&Environment::find(p)), None, "no binary yet");
        fs::create_dir_all(venv_bin(p, "dbt-score").parent().unwrap()).unwrap();
        fs::write(venv_bin(p, "dbt-score"), "").unwrap();
        let d = detect(&Environment::find(p)).unwrap();
        assert_eq!(d.binary, venv_bin(p, "dbt-score"));
        assert_eq!(d.fail_project_under, Some(9.0));
        assert_eq!(d.fail_any_item_under, None);
        fs::write(p.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        assert_eq!(detect(&Environment::find(p)), None, "binary but no table");
    }
}
