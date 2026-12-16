//! Insights and Diagnostics maths (rulings 12 and 13), over rows the store hands over. Pure;
//! the glue is in `core/insights.rs`.

use crate::types::*;
use chrono::{DateTime, Duration, Utc};
use std::collections::{BTreeMap, BTreeSet};

/// The current window; the previous one is as long, just before it.
pub const WINDOW_DAYS: i64 = 14;
/// Flakiness looks at this many newest results.
pub const FLAKY_WINDOW: usize = 20;
const MAX_NODES: usize = 12;

/// One stored result, as Insights reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResultPoint {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub status: String,
    pub execution_time: Option<f64>,
    /// RFC 3339: when the node finished, else when its run started.
    pub at: Option<String>,
    pub run_id: RunId,
    pub cost: NodeCost,
}

pub fn is_fail(status: &str) -> bool {
    matches!(status, "error" | "fail" | "runtime error")
}

fn is_pass(status: &str) -> bool {
    matches!(status, "success" | "pass" | "warn")
}

pub fn median(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    let mut s = xs.to_vec();
    s.sort_by(f64::total_cmp);
    let m = s.len() / 2;
    Some(if s.len() % 2 == 1 {
        s[m]
    } else {
        (s[m - 1] + s[m]) / 2.0
    })
}

/// Status flips between pass and fail, oldest first. Skipped and other statuses don't count and
/// don't break a streak: pass, skipped, fail is one flip.
pub fn flips<'a>(statuses: impl IntoIterator<Item = &'a str>) -> u32 {
    let mut prev: Option<bool> = None;
    let mut n = 0;
    for s in statuses {
        let failed = if is_fail(s) {
            true
        } else if is_pass(s) {
            false
        } else {
            continue;
        };
        if prev.is_some_and(|p| p != failed) {
            n += 1;
        }
        prev = Some(failed);
    }
    n
}

fn when(p: &ResultPoint) -> Option<DateTime<Utc>> {
    p.at.as_deref().and_then(crate::util::parse_ts)
}

/// One row per node with a non-skipped result in the last [`WINDOW_DAYS`] before `now`.
/// `points` in any order. Nodes are sorted by name; the page sorts them its own ways.
pub fn node_insights(points: &[ResultPoint], now: DateTime<Utc>) -> Vec<NodeInsight> {
    let since = now - Duration::days(WINDOW_DAYS);
    let before = since - Duration::days(WINDOW_DAYS);
    let mut by_node: BTreeMap<&str, Vec<&ResultPoint>> = BTreeMap::new();
    for p in points {
        by_node.entry(&p.unique_id).or_default().push(p);
    }
    let mut out = Vec::new();
    for (uid, mut ps) in by_node {
        ps.sort_by_key(|p| (when(p), p.run_id));
        let counted = |p: &&&ResultPoint| p.status != "skipped";
        let current: Vec<&&ResultPoint> = ps
            .iter()
            .filter(|p| when(p).is_some_and(|t| t >= since))
            .filter(counted)
            .collect();
        if current.is_empty() {
            continue;
        }
        let previous: Vec<&&ResultPoint> = ps
            .iter()
            .filter(|p| when(p).is_some_and(|t| t >= before && t < since))
            .filter(counted)
            .collect();
        let times = |v: &[&&ResultPoint]| -> Vec<f64> {
            v.iter().filter_map(|p| p.execution_time).collect()
        };
        let median_secs = median(&times(&current));
        let prev_median_secs = median(&times(&previous));
        let change = match (median_secs, prev_median_secs) {
            (Some(m), Some(p)) if p > 0.0 => Some(m / p - 1.0),
            _ => None,
        };
        let failed = current.iter().filter(|p| is_fail(&p.status)).count();
        let newest = ps.len().saturating_sub(FLAKY_WINDOW);
        let last = ps.last().expect("a node has at least one result");
        let cost = ps
            .iter()
            .rev()
            .map(|p| &p.cost)
            .find(|c| **c != NodeCost::default())
            .cloned()
            .unwrap_or_default();
        out.push(NodeInsight {
            unique_id: uid.to_string(),
            name: last.name.clone(),
            resource_type: last.resource_type.clone(),
            runs: current.len() as u32,
            median_secs,
            prev_median_secs,
            change,
            fail_rate: failed as f64 / current.len() as f64,
            flips: flips(ps[newest..].iter().map(|p| p.status.as_str())),
            total_secs: times(&current).iter().sum(),
            last_status: last.status.clone(),
            last_at: last.at.clone(),
            last_run_id: last.run_id,
            cost,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.unique_id.cmp(&b.unique_id)));
    out
}

/// A warn or error log line with the run it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagLine {
    pub line: LogLine,
    pub run_id: RunId,
    pub source: String,
    /// The line's time, else its run's start.
    pub at: Option<String>,
}

/// Groups warn and error lines by event code (ruling 13, Wave 6 task 7). Result events are left
/// out: a model or test outcome is Insights' business. `name_of` gives a node's display name.
pub fn diagnostics(lines: &[DiagLine], name_of: impl Fn(&str) -> String) -> Vec<DiagnosticGroup> {
    struct Acc<'a> {
        event: Option<String>,
        error: bool,
        count: u32,
        newest: &'a DiagLine,
        nodes: BTreeSet<&'a str>,
        sources: BTreeSet<&'a str>,
    }
    let mut groups: BTreeMap<&str, Acc> = BTreeMap::new();
    for d in lines {
        let l = &d.line;
        if !matches!(l.level.as_str(), "warn" | "error")
            || crate::dbt::log::is_result_event(l.event.as_deref())
        {
            continue;
        }
        let code = l.code.as_deref().unwrap_or("");
        let a = groups.entry(code).or_insert_with(|| Acc {
            event: None,
            error: false,
            count: 0,
            newest: d,
            nodes: BTreeSet::new(),
            sources: BTreeSet::new(),
        });
        a.count += 1;
        a.error |= l.level == "error";
        if a.event.is_none() {
            a.event = l.event.clone();
        }
        if (d.at.as_deref(), d.run_id) >= (a.newest.at.as_deref(), a.newest.run_id) {
            a.newest = d;
        }
        if let Some(u) = &l.unique_id {
            a.nodes.insert(u);
        }
        a.sources.insert(&d.source);
    }
    let mut out: Vec<DiagnosticGroup> = groups
        .into_iter()
        .map(|(code, a)| {
            let mut nodes: Vec<FailureRef> = a
                .nodes
                .iter()
                .map(|u| FailureRef {
                    unique_id: u.to_string(),
                    name: name_of(u),
                })
                .collect();
            nodes.sort_by(|x, y| x.name.cmp(&y.name));
            let node_count = nodes.len() as u32;
            nodes.truncate(MAX_NODES);
            let mut sources: Vec<String> = a.sources.iter().map(|s| s.to_string()).collect();
            sources.sort_by_key(|s| (s != crate::store::LOCAL, s.clone()));
            DiagnosticGroup {
                code: code.to_string(),
                event: a.event,
                level: if a.error { "error" } else { "warn" }.into(),
                count: a.count,
                sample: crate::util::clean_dbt_msg(&a.newest.line.message),
                nodes,
                node_count,
                sources,
                last_run_id: a.newest.run_id,
                last_at: a.newest.at.clone(),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (b.level == "error")
            .cmp(&(a.level == "error"))
            .then(b.count.cmp(&a.count))
            .then(a.code.cmp(&b.code))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(days_ago: i64, now: DateTime<Utc>) -> Option<String> {
        Some((now - Duration::days(days_ago)).to_rfc3339())
    }

    fn pt(
        uid: &str,
        status: &str,
        secs: f64,
        days_ago: i64,
        run: RunId,
        now: DateTime<Utc>,
    ) -> ResultPoint {
        ResultPoint {
            unique_id: uid.into(),
            name: uid.rsplit('.').next().unwrap().into(),
            resource_type: uid.split('.').next().unwrap().into(),
            status: status.into(),
            execution_time: Some(secs),
            at: at(days_ago, now),
            run_id: run,
            cost: NodeCost::default(),
        }
    }

    #[test]
    fn median_of_odd_even_and_empty() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3.0]), Some(3.0));
        assert_eq!(median(&[5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
    }

    #[test]
    fn flips_count_pass_fail_changes_only() {
        assert_eq!(flips(["pass", "pass", "pass"]), 0);
        assert_eq!(flips(["pass", "fail", "pass", "fail"]), 3);
        // skipped doesn't break or make a streak; warn counts as passing
        assert_eq!(
            flips(["success", "skipped", "error", "skipped", "error"]),
            1
        );
        assert_eq!(flips(["warn", "fail", "runtime error", "pass"]), 2);
        assert_eq!(flips([]), 0);
    }

    #[test]
    fn insights_per_node() {
        let now = crate::util::parse_ts("2026-12-13T12:00:00Z").unwrap();
        let mut points = vec![];
        // got slower: 10s two weeks ago, 20s now
        for (i, d) in [20, 18, 16].into_iter().enumerate() {
            points.push(pt("model.p.slow", "success", 10.0, d, i as i64 + 1, now));
        }
        for (i, d) in [5, 3, 1].into_iter().enumerate() {
            points.push(pt("model.p.slow", "success", 20.0, d, i as i64 + 10, now));
        }
        // flaky test: pass fail pass fail in the window, plus a skip
        for (i, s) in ["pass", "fail", "skipped", "pass", "fail"]
            .into_iter()
            .enumerate()
        {
            points.push(pt("test.p.flaky", s, 1.0, 6 - i as i64, i as i64 + 20, now));
        }
        // only old results: left out
        points.push(pt("model.p.gone", "success", 1.0, 20, 1, now));
        let mut costly = pt("model.p.slow", "success", 20.0, 0, 30, now);
        costly.cost.query_id = Some("q1".into());
        points.push(costly);
        // a newer result without cost keeps the older one's
        points.push(pt("model.p.slow", "success", 20.0, 0, 31, now));

        let out = node_insights(&points, now);
        let ids: Vec<&str> = out.iter().map(|n| n.unique_id.as_str()).collect();
        assert_eq!(ids, vec!["test.p.flaky", "model.p.slow"], "by name");
        let slow = &out[1];
        assert_eq!(slow.runs, 5);
        assert_eq!(slow.median_secs, Some(20.0));
        assert_eq!(slow.prev_median_secs, Some(10.0));
        assert_eq!(slow.change, Some(1.0));
        assert_eq!(slow.fail_rate, 0.0);
        assert_eq!(slow.total_secs, 100.0);
        assert_eq!(slow.last_run_id, 31);
        assert_eq!(slow.cost.query_id.as_deref(), Some("q1"));
        let flaky = &out[0];
        assert_eq!(flaky.runs, 4, "skipped results don't count");
        assert_eq!(flaky.fail_rate, 0.5);
        assert_eq!(flaky.flips, 3);
        assert_eq!(flaky.change, None, "nothing to compare with");
        assert_eq!(flaky.last_status, "fail");
    }

    #[test]
    fn flakiness_looks_at_the_newest_20_results() {
        let now = crate::util::parse_ts("2026-12-13T12:00:00Z").unwrap();
        let mut points = vec![];
        // 10 alternating old results, then 20 passes
        for i in 0..30 {
            let s = if i < 10 && i % 2 == 1 { "fail" } else { "pass" };
            let mut p = pt("test.p.t", s, 1.0, 0, i, now);
            p.at = Some((now - Duration::minutes(100 - i)).to_rfc3339());
            points.push(p);
        }
        assert_eq!(node_insights(&points, now)[0].flips, 0);
    }

    fn diag(
        code: &str,
        level: &str,
        event: &str,
        node: Option<&str>,
        run: RunId,
        source: &str,
    ) -> DiagLine {
        DiagLine {
            line: LogLine {
                ts: None,
                level: level.into(),
                code: Some(code.into()),
                event: Some(event.into()),
                unique_id: node.map(String::from),
                message: format!("[{level}] [{event}]: message of run {run}"),
            },
            run_id: run,
            source: source.into(),
            at: Some(format!("2026-12-1{run}T10:00:00Z")),
        }
    }

    #[test]
    fn diagnostics_group_by_code_errors_first() {
        let lines = vec![
            diag("1097", "warn", "UnusedResourceConfigPath", None, 1, "local"),
            diag("1097", "warn", "UnusedResourceConfigPath", None, 2, "prod"),
            diag("1097", "warn", "UnusedResourceConfigPath", None, 3, "prod"),
            diag(
                "1308",
                "error",
                "DbDriverFailed",
                Some("model.p.b"),
                2,
                "prod",
            ),
            diag(
                "1308",
                "error",
                "DbDriverFailed",
                Some("model.p.a"),
                3,
                "local",
            ),
            diag(
                "Q012",
                "error",
                "LogModelResult",
                Some("model.p.a"),
                3,
                "local",
            ),
            diag("A001", "info", "MainReportVersion", None, 3, "local"),
        ];
        let g = diagnostics(&lines, |u| u.rsplit('.').next().unwrap().to_string());
        assert_eq!(g.len(), 2, "result events and info lines are left out");
        assert_eq!(g[0].code, "1308");
        assert_eq!(g[0].level, "error");
        assert_eq!(g[0].count, 2);
        assert_eq!(
            g[0].nodes
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(g[0].node_count, 2);
        assert_eq!(g[0].sources, vec!["local", "prod"]);
        assert_eq!(g[0].last_run_id, 3);
        assert_eq!(g[1].code, "1097");
        assert_eq!(g[1].count, 3);
        assert_eq!(g[1].event.as_deref(), Some("UnusedResourceConfigPath"));
        assert_eq!(
            g[1].sample, "message of run 3",
            "the newest, without dbt's prefix"
        );
        assert!(g[1].nodes.is_empty());
    }
}
