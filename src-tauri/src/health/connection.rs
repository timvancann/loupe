//! Warehouse connection (plan Task 7, changes spec §3.2): `dbt debug --connection` into a
//! `ConnectionPayload` (target, adapter, message, log tail on failure).
//!
//! Works on the run's stored log lines (`HH:MM:SS level msg`, continuation lines bare), so it
//! needs nothing but what `finish` already has. Lines recorded from dbt 2.0.18:
//! `Debugging profile: dev`, `Debugging adapter type: duckdb (remote)`,
//! `Debugged All checks passed!`, and an error event on failure.

use crate::types::{ConnectionPayload, HealthStatus};
use crate::util;

/// Lines kept for a failed connection.
pub const TAIL: usize = 50;

/// (level, message) of a stored log line; continuation lines have no level.
pub fn split_log_line(line: &str) -> (Option<&str>, &str) {
    let mut parts = line.splitn(3, char::is_whitespace);
    let (Some(time), Some(level)) = (parts.next(), parts.next()) else {
        return (None, line);
    };
    let is_time = time.len() == 8 && time.chars().filter(|c| *c == ':').count() == 2;
    if is_time && matches!(level, "info" | "warn" | "warning" | "error" | "debug") {
        (Some(level), parts.next().unwrap_or("").trim_start())
    } else {
        (None, line)
    }
}

/// The check's status, its one-line summary and payload. `fallback_target` is the run's target.
pub fn parse(
    log: &[String],
    exit: Option<i32>,
    fallback_target: Option<&str>,
) -> (HealthStatus, String, ConnectionPayload) {
    let mut target = None;
    let mut adapter = None;
    let mut ok_msg = None;
    let mut error = None;
    for l in log {
        let (level, msg) = split_log_line(l);
        if let Some(t) = msg.strip_prefix("Debugging profile: ") {
            target = Some(t.trim().to_string());
        } else if let Some(a) = msg.strip_prefix("Debugging adapter type: ") {
            adapter = a.split_whitespace().next().map(String::from);
        } else if let Some(m) = msg.strip_prefix("Debugged ") {
            ok_msg = Some(m.trim().to_string());
        } else if level == Some("error") && error.is_none() {
            let m = util::clean_dbt_msg(msg);
            if !m.is_empty() {
                error = Some(m);
            }
        }
    }
    let target = target.or(fallback_target.map(String::from));
    let ok = exit == Some(0);
    let message = if ok {
        ok_msg.unwrap_or_else(|| "Connection test passed.".into())
    } else {
        error
            .or_else(|| {
                log.iter()
                    .rev()
                    .find(|l| l.starts_with("dbt exited") || l.contains("Could not start dbt"))
                    .cloned()
            })
            .unwrap_or_else(|| "The connection test failed.".into())
    };
    let who = [adapter.as_deref(), target.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let summary = match (ok, who.is_empty()) {
        (true, true) => "ok".to_string(),
        (true, false) => format!("ok, {who}"),
        (false, true) => "failed".to_string(),
        (false, false) => format!("failed, {who}"),
    };
    let log_tail = (!ok).then(|| {
        let skip = log.len().saturating_sub(TAIL);
        log[skip..].to_vec()
    });
    (
        if ok {
            HealthStatus::Success
        } else {
            HealthStatus::Error
        },
        summary,
        ConnectionPayload {
            target,
            adapter,
            message,
            log_tail,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded JSON log as the run stores it.
    fn stored(name: &str) -> Vec<String> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .flat_map(|l| crate::dbt::log::parse_line(l).log)
            .collect()
    }

    #[test]
    fn connection_ok() {
        let (s, summary, p) = parse(&stored("debug_connection_ok.log"), Some(0), None);
        assert_eq!(s, HealthStatus::Success);
        assert_eq!(summary, "ok, duckdb dev");
        assert_eq!(p.adapter.as_deref(), Some("duckdb"));
        assert_eq!(p.target.as_deref(), Some("dev"));
        assert_eq!(p.message, "All checks passed!");
        assert_eq!(p.log_tail, None);
    }

    #[test]
    fn connection_failed() {
        let log = stored("debug_connection_fail.log");
        let (s, summary, p) = parse(&log, Some(1), Some("other"));
        assert_eq!(s, HealthStatus::Error);
        assert_eq!(summary, "failed, duckdb ci");
        assert!(
            p.message
                .starts_with("dbt was unable to connect to the database"),
            "{}",
            p.message
        );
        assert_eq!(p.log_tail.unwrap().len(), log.len().min(TAIL));
        // dbt never started: only loupe's line
        let (s, summary, p) = parse(
            &["Could not start dbt at /x: No such file".to_string()],
            None,
            Some("dev"),
        );
        assert_eq!(s, HealthStatus::Error);
        assert_eq!(summary, "failed, dev");
        assert!(p.message.contains("Could not start dbt"));
    }

    #[test]
    fn log_line_split() {
        assert_eq!(
            split_log_line("13:22:41 error [x]: boom"),
            (Some("error"), "[x]: boom")
        );
        assert_eq!(split_log_line("continued text"), (None, "continued text"));
    }
}
