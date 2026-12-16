//! Parser for dbt's `--log-format json` lines (D5). The only place that knows the event shapes,
//! so switching to dbt's OTel output stays a local change.

use crate::types::LogLine;
use serde::Deserialize;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawLine {
    data: RawData,
    info: RawInfo,
}

/// Fallback when `data` has an unexpected shape for the typed parse.
#[derive(Debug, Deserialize)]
struct InfoOnly {
    info: RawInfo,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawInfo {
    name: String,
    level: String,
    msg: String,
    ts: String,
    invocation_id: Option<String>,
    code: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawData {
    node_info: Option<NodeInfo>,
    run_result: Option<RunResult>,
    total: Option<u32>,
    columns: Option<Vec<String>>,
    preview: Option<String>,
    /// Result events (LogModelResult, LogTestResult, ...): the node's outcome.
    status: Option<String>,
}

#[derive(Debug, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct NodeInfo {
    pub unique_id: String,
    pub node_name: String,
    pub resource_type: String,
    pub node_status: String,
    pub node_started_at: String,
    pub node_finished_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RunResult {
    status: Option<String>,
    execution_time: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    NodeStarted(NodeInfo),
    NodeFinished {
        info: NodeInfo,
        status: String,
        execution_time: Option<f64>,
    },
    /// An error-level event tied to a node: its message.
    NodeError {
        unique_id: String,
        message: String,
    },
    CommandCompleted,
    ShowNode {
        columns: Vec<String>,
        preview: String,
    },
    Other,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub event: Event,
    /// Lines for the raw log (empty for debug events).
    pub log: Vec<String>,
    pub level: String,
    /// The message, for error collection.
    pub msg: String,
    pub invocation_id: Option<String>,
    /// From LogStartLine: how many nodes this run executes.
    pub total: Option<u32>,
    pub json: bool,
    /// The node the event is about (its node_info), for scoping the log to a node.
    pub node: Option<String>,
    /// dbt's event code and name, and the event's timestamp (empty for non-JSON lines).
    pub code: Option<String>,
    pub name: String,
    pub ts: String,
    /// Result events: the node's outcome.
    pub status: Option<String>,
}

impl Line {
    /// The line as the stored log keeps it (ruling 13); None for debug events, which the raw
    /// log skips too. Non-JSON output counts as info.
    pub fn log_line(&self) -> Option<LogLine> {
        if self.log.is_empty() {
            return None;
        }
        let message = if self.json {
            self.msg.trim_matches(|c| c == '\n' || c == '\r').trim_end()
        } else {
            self.msg.as_str()
        };
        Some(LogLine {
            ts: Some(self.ts.clone()).filter(|t| !t.is_empty()),
            level: effective_level(&self.level, self.status.as_deref()),
            code: self.code.clone().filter(|c| !c.is_empty()),
            event: Some(self.name.clone()).filter(|n| !n.is_empty()),
            unique_id: self.node.clone(),
            message: message.to_string(),
        })
    }
}

/// info, warn or error. A result event that warned or failed is raised to warn or error: dbt
/// logs "Warned ... test x" at info.
pub fn effective_level(level: &str, status: Option<&str>) -> String {
    let base = match level {
        "warning" => "warn",
        "warn" | "error" => level,
        _ => "info",
    };
    let raised = match status.map(str::to_lowercase).as_deref() {
        Some("error" | "fail" | "runtime error") => "error",
        Some("warn") if base == "info" => "warn",
        _ => base,
    };
    raised.to_string()
}

/// Result events report a node's outcome; Diagnostics leaves them to Insights.
pub fn is_result_event(name: Option<&str>) -> bool {
    name.is_some_and(|n| n.starts_with("Log") && n.ends_with("Result"))
}

/// A whole `dbt.log` (JSON lines, as dagster-dbt writes it next to the artifacts): its
/// invocation and its non-debug lines, the newest `cap` kept.
pub fn parse_log_file(text: &str, cap: usize) -> (Option<String>, Vec<LogLine>) {
    // reading from memory cannot fail
    read_log(text.as_bytes(), cap).unwrap_or_default()
}

/// [`parse_log_file`] streamed from a reader, line by line, holding only the newest `cap`
/// lines: a production dbt.log can be large. Non-UTF-8 bytes are replaced.
pub fn read_log(
    r: impl std::io::Read,
    cap: usize,
) -> std::io::Result<(Option<String>, Vec<LogLine>)> {
    use std::io::BufRead;
    let mut inv = None;
    let mut out = std::collections::VecDeque::with_capacity(cap.min(4096));
    let mut reader = std::io::BufReader::new(r);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&buf);
        if l.trim().is_empty() {
            continue;
        }
        let line = parse_line(l.trim_end_matches(['\n', '\r']));
        if inv.is_none() {
            inv = line.invocation_id.clone();
        }
        if let Some(ll) = line.log_line() {
            if out.len() == cap {
                out.pop_front();
            }
            if cap > 0 {
                out.push_back(ll);
            }
        }
    }
    Ok((inv, out.into()))
}

/// dbt's in-flight words map to `running`.
pub fn normalize_status(s: &str) -> String {
    match s {
        "started" | "executing" | "compiling" | "running" => "running".into(),
        "" => "running".into(),
        other => other.to_lowercase(),
    }
}

pub fn parse_line(line: &str) -> Line {
    let trimmed = line.trim_end();
    let not_json = || Line {
        event: Event::Other,
        log: vec![trimmed.to_string()],
        level: String::new(),
        msg: trimmed.to_string(),
        invocation_id: None,
        total: None,
        json: false,
        node: None,
        code: None,
        name: String::new(),
        ts: String::new(),
        status: None,
    };
    if !trimmed.starts_with('{') {
        return not_json();
    }
    let raw: RawLine = match serde_json::from_str(trimmed) {
        Ok(r) => r,
        Err(_) => match serde_json::from_str::<InfoOnly>(trimmed) {
            Ok(i) => RawLine {
                data: RawData::default(),
                info: i.info,
            },
            Err(_) => return not_json(),
        },
    };
    let RawLine { data, info } = raw;
    let node = data
        .node_info
        .as_ref()
        .map(|n| n.unique_id.clone())
        .filter(|u| !u.is_empty());
    let level = info.level.to_lowercase();
    let log = if matches!(level.as_str(), "info" | "warn" | "warning" | "error") {
        format_log(&info.ts, &level, &info.msg)
    } else {
        vec![]
    };
    let event = match info.name.as_str() {
        "NodeStart" | "NodeExecuting" => match data.node_info {
            Some(ni) if !ni.unique_id.is_empty() => Event::NodeStarted(ni),
            _ => Event::Other,
        },
        "NodeFinished" => match data.node_info {
            Some(ni) if !ni.unique_id.is_empty() => {
                let rr = data.run_result.unwrap_or_default();
                let status = normalize_status(rr.status.as_deref().unwrap_or(&ni.node_status));
                Event::NodeFinished {
                    info: ni,
                    status,
                    execution_time: rr.execution_time,
                }
            }
            _ => Event::Other,
        },
        "CommandCompleted" => Event::CommandCompleted,
        "ShowNode" => match data.preview {
            Some(preview) => Event::ShowNode {
                columns: data.columns.unwrap_or_default(),
                preview,
            },
            None => Event::Other,
        },
        _ if level == "error" => match data.node_info {
            Some(ni) if !ni.unique_id.is_empty() => Event::NodeError {
                unique_id: ni.unique_id,
                message: crate::util::clean_dbt_msg(&info.msg),
            },
            _ => Event::Other,
        },
        _ => Event::Other,
    };
    let total = if info.name == "LogStartLine" {
        data.total
    } else {
        None
    };
    Line {
        event,
        log,
        level,
        msg: info.msg,
        invocation_id: info.invocation_id,
        total,
        json: true,
        node,
        code: info.code,
        name: info.name,
        ts: info.ts,
        status: data.status,
    }
}

/// `ts level msg`, one entry per line of a multi-line message.
fn format_log(ts: &str, level: &str, msg: &str) -> Vec<String> {
    let time = ts.get(11..19).unwrap_or(ts);
    let mut out = Vec::new();
    for (i, l) in msg.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        if i == 0 {
            out.push(format!("{time} {level:<5} {l}"));
        } else {
            out.push(l.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_json_kept_as_is() {
        let l = parse_line("Traceback (most recent call last):");
        assert!(!l.json);
        assert_eq!(l.log, vec!["Traceback (most recent call last):"]);
    }

    #[test]
    fn parse_errors_are_error_level() {
        let errors: Vec<String> = include_str!("../../tests/fixtures/parse_error.log")
            .lines()
            .map(parse_line)
            .filter(|l| l.level == "error")
            .map(|l| crate::util::clean_dbt_msg(&l.msg))
            .collect();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("Ref 'nope' not found in project"), "{}", errors[0]);
    }

    #[test]
    fn fixture_events() {
        let text = include_str!("../../tests/fixtures/build_json.log");
        let lines: Vec<Line> = text.lines().map(parse_line).collect();
        assert!(lines.iter().all(|l| l.json));
        let finished: Vec<_> = lines
            .iter()
            .filter_map(|l| match &l.event {
                Event::NodeFinished { info, status, .. } => {
                    Some((info.unique_id.as_str(), status.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(finished.len(), 7);
        assert!(finished.contains(&("test.v2demo.unique_c_id.549b5a6e6d", "fail")));
        assert!(finished.contains(&("model.v2demo.c", "success")));
        assert!(lines.iter().any(|l| l.event == Event::CommandCompleted));
        assert_eq!(lines.iter().find_map(|l| l.total), Some(7));
        // debug events are not logged; info ones are, with time and level
        assert!(lines.iter().any(|l| l
            .log
            .first()
            .is_some_and(|s| s.contains("info  Started model main.c"))));
        assert!(lines
            .iter()
            .filter(|l| l.level == "debug")
            .all(|l| l.log.is_empty()));
    }
}
