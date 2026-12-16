//! Source freshness (plan Task 7, changes spec §3.3): parse `target/sources.json` into
//! `FreshnessPayload` rows, falling back to the log events when it is missing. Also the
//! manifest side: which sources have a freshness config, and the sources with the most
//! downstream models (the empty state's "where to start").
//!
//! Shapes recorded from dbt 2.0.18: `sources.json` results carry `status` capitalised
//! (`Pass`, `Warn`, `Error`), `max_loaded_at_time_ago_in_s` and `criteria`; the log line is
//! `Freshness of raw.raw_payments: warn`. Freshness config lives under `config` in v2 and is
//! mirrored at the top level; an unset limit has `count: null`.

use super::connection::split_log_line;
use crate::types::{FreshnessPayload, FreshnessRow, HealthStatus, TopSource};
use serde::Deserialize;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub count: Option<f64>,
    pub period: Option<String>,
}

impl Limit {
    /// The limit in seconds, when both parts are set.
    pub fn secs(&self) -> Option<f64> {
        let unit = match self.period.as_deref()? {
            "minute" => 60.0,
            "hour" => 3600.0,
            "day" => 86400.0,
            _ => return None,
        };
        Some(self.count? * unit)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Freshness {
    pub warn_after: Option<Limit>,
    pub error_after: Option<Limit>,
}

impl Freshness {
    fn set(&self) -> bool {
        let has = |l: &Option<Limit>| l.as_ref().is_some_and(|l| l.count.is_some());
        has(&self.warn_after) || has(&self.error_after)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SourceConfig {
    pub freshness: Option<Freshness>,
    pub loaded_at_field: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Source {
    pub unique_id: String,
    pub source_name: Option<String>,
    pub name: String,
    pub schema: Option<String>,
    pub identifier: Option<String>,
    pub package_name: Option<String>,
    pub freshness: Option<Freshness>,
    pub loaded_at_field: Option<String>,
    pub config: SourceConfig,
}

impl Source {
    /// "source_name.table_name"
    pub fn label(&self) -> String {
        format!(
            "{}.{}",
            self.source_name.as_deref().unwrap_or(""),
            self.name
        )
    }

    /// Has a freshness config (warn_after, error_after or loaded_at_field), top level or config.
    pub fn configured(&self) -> bool {
        self.freshness.as_ref().is_some_and(Freshness::set)
            || self.config.freshness.as_ref().is_some_and(Freshness::set)
            || self
                .loaded_at_field
                .as_deref()
                .is_some_and(|s| !s.is_empty())
            || self
                .config
                .loaded_at_field
                .as_deref()
                .is_some_and(|s| !s.is_empty())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct NodeType {
    resource_type: String,
}

/// The slice of manifest.json Health needs for sources.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SourcesManifest {
    pub sources: HashMap<String, Source>,
    nodes: HashMap<String, NodeType>,
    child_map: HashMap<String, Vec<String>>,
}

impl SourcesManifest {
    pub fn from_slice(b: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(b)
    }

    pub fn configured(&self) -> u32 {
        self.sources.values().filter(|s| s.configured()).count() as u32
    }

    /// Distinct models downstream of a node, at any depth.
    fn downstream_models(&self, id: &str) -> u32 {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut q: VecDeque<&str> = VecDeque::from([id]);
        let mut n = 0;
        while let Some(x) = q.pop_front() {
            for c in self.child_map.get(x).into_iter().flatten() {
                if seen.insert(c.as_str()) {
                    if self
                        .nodes
                        .get(c)
                        .is_some_and(|t| t.resource_type == "model")
                    {
                        n += 1;
                    }
                    q.push_back(c.as_str());
                }
            }
        }
        n
    }

    /// The `limit` sources with the most downstream models (ties by name).
    pub fn top_sources(&self, limit: usize) -> Vec<TopSource> {
        let mut out: Vec<TopSource> = self
            .sources
            .values()
            .map(|s| TopSource {
                unique_id: s.unique_id.clone(),
                name: s.label(),
                downstream: self.downstream_models(&s.unique_id),
            })
            .collect();
        out.sort_by(|a, b| b.downstream.cmp(&a.downstream).then(a.name.cmp(&b.name)));
        out.truncate(limit);
        out
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SourcesJson {
    metadata: Meta,
    results: Vec<ResultJson>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Meta {
    invocation_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ResultJson {
    unique_id: String,
    status: String,
    max_loaded_at: Option<String>,
    max_loaded_at_time_ago_in_s: Option<f64>,
    criteria: Option<Freshness>,
    /// dbt 1.x puts a runtime error's text here; 2.0.18 leaves failed sources out instead.
    error: Option<String>,
}

/// The invocation a sources.json belongs to, to tell this run's file from an older one.
pub fn invocation_id(bytes: &[u8]) -> Option<String> {
    serde_json::from_slice::<SourcesJson>(bytes)
        .ok()
        .and_then(|s| s.metadata.invocation_id)
}

fn name_from_id(id: &str) -> String {
    let parts: Vec<&str> = id.split('.').collect();
    match parts.len() {
        n if n >= 4 => format!("{}.{}", parts[n - 2], parts[n - 1]),
        _ => id.to_string(),
    }
}

/// Rows from `sources.json`.
pub fn from_sources_json(bytes: &[u8], m: &SourcesManifest) -> Result<FreshnessPayload, String> {
    let s: SourcesJson =
        serde_json::from_slice(bytes).map_err(|e| format!("Could not read sources.json: {e}"))?;
    let rows = s
        .results
        .into_iter()
        .map(|r| {
            let src = m.sources.get(&r.unique_id);
            let crit = r.criteria.unwrap_or_default();
            FreshnessRow {
                name: src
                    .map(Source::label)
                    .unwrap_or_else(|| name_from_id(&r.unique_id)),
                unique_id: r.unique_id,
                status: r.status.to_lowercase(),
                max_loaded_at: r.max_loaded_at,
                age_secs: r.max_loaded_at_time_ago_in_s,
                warn_after: crit.warn_after.as_ref().and_then(Limit::secs),
                error_after: crit.error_after.as_ref().and_then(Limit::secs),
                message: r.error.filter(|e| !e.is_empty()),
            }
        })
        .collect();
    Ok(payload(rows, m))
}

/// The rows of a finished freshness run. sources.json when it is this run's (`sources_json`),
/// else the log lines. dbt 2.0.18 leaves a source it could not query out of sources.json and
/// reports the error without naming the node, so such a source comes from its log line as a
/// runtime error and gets the error text that names its table (`errors`: the run's error-level
/// messages that no node claimed).
pub fn from_run(
    sources_json: Option<&[u8]>,
    log: &[String],
    errors: &[String],
    m: &SourcesManifest,
) -> FreshnessPayload {
    let logged = from_log(log, m);
    let Some(mut p) = sources_json.and_then(|b| from_sources_json(b, m).ok()) else {
        return logged;
    };
    let have: HashSet<String> = p.rows.iter().map(|r| r.unique_id.clone()).collect();
    for mut r in logged.rows {
        if !have.contains(&r.unique_id) {
            r.status = "runtime error".into();
            p.rows.push(r);
        }
    }
    attach_errors(&mut p.rows, errors, m);
    payload(p.rows, m)
}

/// Gives each runtime-error row without a message the error that names its relation
/// (`schema.identifier`, case and quotes ignored); one leftover row and one leftover error pair up.
fn attach_errors(rows: &mut [FreshnessRow], errors: &[String], m: &SourcesManifest) {
    let norm = |s: &str| s.to_lowercase().replace(['"', '`'], "");
    let mut free: Vec<(String, String)> = errors
        .iter()
        .filter(|e| !e.contains("StaleSource"))
        .map(|e| (norm(e), error_text(e)))
        .collect();
    let open = |r: &FreshnessRow| r.status == "runtime error" && r.message.is_none();
    for r in rows.iter_mut().filter(|r| open(r)) {
        let Some(s) = m.sources.get(&r.unique_id) else {
            continue;
        };
        let Some(schema) = s.schema.as_deref() else {
            continue;
        };
        let rel = norm(&format!(
            "{schema}.{}",
            s.identifier.as_deref().unwrap_or(&s.name)
        ));
        if let Some(i) = free.iter().position(|(n, _)| n.contains(&rel)) {
            r.message = Some(free.remove(i).1);
        }
    }
    let left: Vec<usize> = (0..rows.len()).filter(|&i| open(&rows[i])).collect();
    if left.len() == 1 && free.len() == 1 {
        rows[left[0]].message = Some(free.remove(0).1);
    }
}

/// dbt's error message without its `[error] [Code]` prefix and the file pointer lines.
fn error_text(msg: &str) -> String {
    crate::util::clean_dbt_msg(msg)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-->") && !l.starts_with("(in "))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A duration as the Health page writes it: `40 min`, `26 h`, `11 d`.
fn fmt_secs(secs: f64) -> String {
    if secs < 3600.0 {
        format!("{} min", (secs / 60.0).round().max(1.0))
    } else if secs < 2.0 * 86400.0 {
        format!("{} h", (secs / 3600.0).round())
    } else {
        format!("{} d", (secs / 86400.0).round())
    }
}

/// A configured limit, exact: `50 h` stays `50 h`, `48 h` is `2 d`.
fn fmt_limit(secs: f64) -> String {
    if secs >= 2.0 * 86400.0 && secs % 86400.0 == 0.0 {
        format!("{} d", secs / 86400.0)
    } else if secs >= 3600.0 && secs % 3600.0 == 0.0 {
        format!("{} h", secs / 3600.0)
    } else {
        format!("{} min", (secs / 60.0).round().max(1.0))
    }
}

/// The line a freshness row gets in a run's results: why it has its status.
pub fn describe(r: &FreshnessRow) -> String {
    if r.status == "runtime error" {
        return r
            .message
            .clone()
            .unwrap_or_else(|| "Could not be checked; the Log tab has dbt's error.".to_string());
    }
    let limit = |label: &str, l: Option<f64>| l.map(|s| format!("{label} after {}", fmt_limit(s)));
    let limits: Vec<String> = [limit("warn", r.warn_after), limit("error", r.error_after)]
        .into_iter()
        .flatten()
        .collect();
    let age = r
        .age_secs
        .map(|a| format!("Last loaded {} ago", fmt_secs(a)));
    match (age, limits.is_empty()) {
        (Some(a), false) => format!("{a}; {}", limits.join(", ")),
        (Some(a), true) => a,
        (None, false) => limits.join(", "),
        (None, true) => String::new(),
    }
}

/// Rows from the run's log lines (`Freshness of raw.raw_payments: warn`), when dbt wrote no
/// sources.json. Ages and limits are unknown here.
pub fn from_log(log: &[String], m: &SourcesManifest) -> FreshnessPayload {
    let mut rows = Vec::new();
    for l in log {
        let (_, msg) = split_log_line(l);
        let Some(rest) = msg.strip_prefix("Freshness of ") else {
            continue;
        };
        let Some((name, status)) = rest.rsplit_once(": ") else {
            continue;
        };
        // dbt may print the table's identifier: match the name first, then the identifier.
        let src = m.sources.values().find(|s| s.label() == name).or_else(|| {
            m.sources.values().find(|s| {
                s.identifier.as_deref().is_some_and(|i| {
                    format!("{}.{i}", s.source_name.as_deref().unwrap_or("")) == name
                })
            })
        });
        rows.push(FreshnessRow {
            unique_id: src
                .map(|s| s.unique_id.clone())
                .unwrap_or_else(|| format!("source.{name}")),
            name: src.map(Source::label).unwrap_or_else(|| name.to_string()),
            status: status.trim().to_lowercase(),
            max_loaded_at: None,
            age_secs: None,
            warn_after: None,
            error_after: None,
            message: None,
        });
    }
    payload(rows, m)
}

fn closeness(r: &FreshnessRow) -> f64 {
    if r.status == "runtime error" {
        return f64::INFINITY;
    }
    match (r.age_secs, r.error_after.or(r.warn_after)) {
        (Some(a), Some(l)) if l > 0.0 => a / l,
        _ => -1.0,
    }
}

fn payload(mut rows: Vec<FreshnessRow>, m: &SourcesManifest) -> FreshnessPayload {
    rows.sort_by(|a, b| {
        closeness(b)
            .total_cmp(&closeness(a))
            .then_with(|| a.name.cmp(&b.name))
    });
    let unconfigured = (m.sources.len() as u32).saturating_sub(m.configured());
    FreshnessPayload { rows, unconfigured }
}

/// Status and summary of a freshness result.
pub fn status(p: &FreshnessPayload) -> (HealthStatus, String) {
    let count = |s: &str| p.rows.iter().filter(|r| r.status == s).count();
    let (err, rt, warn, pass) = (
        count("error"),
        count("runtime error"),
        count("warn"),
        count("pass"),
    );
    if p.rows.is_empty() {
        return (HealthStatus::None, "no source was checked".into());
    }
    let mut parts = Vec::new();
    if err > 0 {
        parts.push(format!("{err} stale"));
    }
    if rt > 0 {
        parts.push(format!("{rt} could not be checked"));
    }
    if warn > 0 {
        parts.push(format!("{warn} warn"));
    }
    if pass > 0 {
        parts.push(format!("{pass} fresh"));
    }
    let s = if err + rt > 0 {
        HealthStatus::Error
    } else if warn > 0 {
        HealthStatus::Warn
    } else {
        HealthStatus::Success
    };
    (s, parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> SourcesManifest {
        serde_json::from_value(json!({
            "sources": {
                "source.p.raw.raw_payments": {"unique_id": "source.p.raw.raw_payments",
                    "source_name": "raw", "name": "raw_payments",
                    "config": {"loaded_at_field": "ts", "freshness": {
                        "warn_after": {"count": 1, "period": "hour"},
                        "error_after": {"count": 24, "period": "hour"}}}},
                "source.p.raw.raw_orders_src": {"unique_id": "source.p.raw.raw_orders_src",
                    "source_name": "raw", "name": "raw_orders_src", "identifier": "raw_payments",
                    "freshness": {"warn_after": {"count": 1, "period": "hour"},
                                  "error_after": {"count": null, "period": null}}},
                "source.p.raw.nothing": {"unique_id": "source.p.raw.nothing",
                    "source_name": "raw", "name": "nothing",
                    "freshness": {"warn_after": {"count": null, "period": null},
                                  "error_after": {"count": null, "period": null}},
                    "config": {"loaded_at_field": null}}
            },
            "nodes": {
                "model.p.a": {"resource_type": "model"},
                "model.p.b": {"resource_type": "model"},
                "test.p.t": {"resource_type": "test"}
            },
            "child_map": {
                "source.p.raw.raw_payments": ["model.p.a", "test.p.t"],
                "model.p.a": ["model.p.b"],
                "source.p.raw.nothing": ["model.p.b"]
            }
        }))
        .unwrap()
    }

    #[test]
    fn configured_count_and_top_sources() {
        let m = manifest();
        assert_eq!(m.configured(), 2);
        let top = m.top_sources(10);
        assert_eq!(
            top.iter()
                .map(|t| (t.name.as_str(), t.downstream))
                .collect::<Vec<_>>(),
            vec![
                ("raw.raw_payments", 2),
                ("raw.nothing", 1),
                ("raw.raw_orders_src", 0)
            ]
        );
        assert_eq!(m.top_sources(1).len(), 1);
    }

    /// Real sources.json written by dbt 2.0.18 on the fixture project.
    #[test]
    fn recorded_sources_json() {
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/sources_fixture.json"),
        )
        .unwrap();
        let mut m = manifest();
        // the recorded ids carry the fixture's package name
        let s = m.sources.remove("source.p.raw.raw_payments").unwrap();
        m.sources
            .insert("source.loupe_fixture.raw.raw_payments".into(), s);
        let p = from_sources_json(&bytes, &m).unwrap();
        assert_eq!(p.rows.len(), 2);
        let first = &p.rows[0];
        assert_eq!(first.unique_id, "source.loupe_fixture.raw.raw_orders_src");
        assert_eq!(first.name, "raw.raw_orders_src", "name from the id");
        assert_eq!(first.status, "error");
        assert_eq!(first.age_secs, Some(108000.0));
        assert_eq!(first.warn_after, Some(3600.0));
        assert_eq!(first.error_after, Some(86400.0));
        assert_eq!(p.rows[1].status, "warn");
        assert_eq!(p.rows[1].name, "raw.raw_payments");
        assert_eq!(p.unconfigured, 1);
        assert_eq!(
            status(&p),
            (HealthStatus::Error, "1 stale, 1 warn".to_string())
        );
        assert_eq!(
            invocation_id(&bytes).as_deref(),
            Some("01a263fa-9fab-7841-ae53-a7bf92602343")
        );
    }

    #[test]
    fn sorting_and_runtime_errors() {
        let bytes = serde_json::to_vec(&json!({"results": [
            {"unique_id": "source.p.s.a", "status": "Pass", "max_loaded_at_time_ago_in_s": 10.0,
             "criteria": {"error_after": {"count": 1, "period": "minute"}}},
            {"unique_id": "source.p.s.b", "status": "Pass", "max_loaded_at_time_ago_in_s": 50.0,
             "criteria": {"error_after": {"count": 1, "period": "minute"}}},
            {"unique_id": "source.p.s.c", "status": "runtime error", "error": "boom"},
            {"unique_id": "source.p.s.d", "status": "Pass"}
        ]}))
        .unwrap();
        let p = from_sources_json(&bytes, &SourcesManifest::default()).unwrap();
        let names: Vec<&str> = p.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["s.c", "s.b", "s.a", "s.d"]);
        assert_eq!(status(&p).0, HealthStatus::Error);
        assert_eq!(
            status(&FreshnessPayload {
                rows: vec![],
                unconfigured: 0
            })
            .0,
            HealthStatus::None
        );
    }

    #[test]
    fn log_fallback() {
        let log = vec![
            "07:21:39 info  Freshness of raw.raw_payments: warn".to_string(),
            "07:21:39 info  Freshness of raw.unknown: pass".to_string(),
            "07:21:39 info  Started source raw.raw_payments".to_string(),
        ];
        let p = from_log(&log, &manifest());
        assert_eq!(p.rows.len(), 2);
        let w = p.rows.iter().find(|r| r.status == "warn").unwrap();
        assert_eq!(w.unique_id, "source.p.raw.raw_payments");
        assert!(p.rows.iter().any(|r| r.unique_id == "source.raw.unknown"));
    }

    fn fr_manifest() -> SourcesManifest {
        let src = |name: &str| {
            json!({"unique_id": format!("source.loupe_fixture.fr.{name}"), "source_name": "fr",
                   "name": name, "schema": "main", "identifier": name})
        };
        serde_json::from_value(json!({"sources": {
            "source.loupe_fixture.fr.old_load": src("old_load"),
            "source.loupe_fixture.fr.new_load": src("new_load"),
            "source.loupe_fixture.fr.missing_table": src("missing_table"),
        }}))
        .unwrap()
    }

    /// A real dbt 2.0.18 freshness run on duckdb: one stale source, one fresh, one whose table
    /// does not exist (left out of sources.json, its error names no node).
    #[test]
    fn recorded_run_with_a_missing_table() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let lines = std::fs::read_to_string(dir.join("freshness_runtime_error.log")).unwrap();
        let sources = std::fs::read(dir.join("sources_runtime_error.json")).unwrap();
        let mut log = Vec::new();
        let mut errors = Vec::new();
        for l in lines.lines() {
            let p = crate::dbt::log::parse_line(l);
            log.extend(p.log);
            if p.level == "error" && p.event == crate::dbt::log::Event::Other {
                errors.push(p.msg);
            }
        }
        let p = from_run(Some(&sources), &log, &errors, &fr_manifest());
        assert_eq!(p.rows.len(), 3, "the missing table is a row too");
        let missing = &p.rows[0];
        assert_eq!(missing.name, "fr.missing_table");
        assert_eq!(missing.status, "runtime error");
        let msg = missing.message.as_deref().unwrap();
        assert!(
            msg.starts_with("Catalog Error: Table with name missing_table does not exist!"),
            "{msg}"
        );
        assert!(!msg.contains("[error]"));
        assert_eq!(describe(missing), msg);
        assert_eq!(
            status(&p),
            (
                HealthStatus::Error,
                "1 stale, 1 could not be checked, 1 fresh".to_string()
            )
        );
        let stale = p.rows.iter().find(|r| r.name == "fr.old_load").unwrap();
        assert!(
            describe(stale).starts_with("Last loaded ")
                && describe(stale).ends_with(" d ago; warn after 26 h, error after 50 h"),
            "{}",
            describe(stale)
        );
        let fresh = p.rows.iter().find(|r| r.name == "fr.new_load").unwrap();
        assert_eq!(
            describe(fresh),
            "Last loaded 1 min ago; warn after 26 h, error after 50 h"
        );
    }

    /// Snowflake names the table upper case and unquoted, with a pointer to a synthetic file.
    #[test]
    fn snowflake_error_matched_by_relation() {
        let mut m = fr_manifest();
        for s in m.sources.values_mut() {
            s.schema = Some("l1_defender_defender".into());
        }
        let log = vec![
            "10:09:32 info  Freshness of fr.old_load: error".to_string(),
            "10:09:32 info  Freshness of fr.missing_table: error".to_string(),
            "10:09:32 info  Freshness of fr.new_load: error".to_string(),
        ];
        let errors = vec![
            "[error] [StaleSource (dbt1063)]: Stale source source.loupe_fixture.fr.old_load".to_string(),
            "[error] [DbSyntaxInvalid (dbt1302)]: [Snowflake] 002003 (42S02): SQL compilation error:\nObject 'DEV.L1_DEFENDER_DEFENDER.NEW_LOAD' does not exist or not authorized.\n(in run/p/models/new_load.sql:1:1)\n  --> run/p/models/new_load.sql:1:1".to_string(),
            "[error] [DbSyntaxInvalid (dbt1302)]: [Snowflake] 002003 (42S02): SQL compilation error:\nObject 'DEV.L1_DEFENDER_DEFENDER.MISSING_TABLE' does not exist or not authorized.".to_string(),
        ];
        let sources = serde_json::to_vec(&json!({"results": [
            {"unique_id": "source.loupe_fixture.fr.old_load", "status": "Error",
             "max_loaded_at_time_ago_in_s": 972439.0}
        ]}))
        .unwrap();
        let p = from_run(Some(&sources), &log, &errors, &m);
        let msg = |n: &str| {
            p.rows
                .iter()
                .find(|r| r.name == n)
                .and_then(|r| r.message.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            msg("fr.new_load"),
            "002003 (42S02): SQL compilation error: Object 'DEV.L1_DEFENDER_DEFENDER.NEW_LOAD' does not exist or not authorized."
        );
        assert!(msg("fr.missing_table").contains("MISSING_TABLE"));
        assert_eq!(
            msg("fr.old_load"),
            "",
            "a stale source keeps its numbers, no error text"
        );
    }

    #[test]
    fn unmatched_runtime_error_points_at_the_log() {
        let r = FreshnessRow {
            unique_id: "s".into(),
            name: "s".into(),
            status: "runtime error".into(),
            max_loaded_at: None,
            age_secs: None,
            warn_after: None,
            error_after: None,
            message: None,
        };
        assert_eq!(
            describe(&r),
            "Could not be checked; the Log tab has dbt's error."
        );
    }
}
