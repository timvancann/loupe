//! Live state of one run, owned by the backend (D11). Log lines and status changes accumulate
//! here and leave as one `RunUpdate` per flush.

use super::log::{Event, Line};
use crate::store::LOG_CAP;
use crate::types::*;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

pub const LOG_TAIL: usize = 200;
/// The message of nodes relabelled skipped because the run was cancelled or crashed.
pub const STOPPED: &str = "Stopped before it finished.";

#[derive(Debug, Clone, Default)]
pub struct NodeRun {
    pub name: String,
    pub resource_type: String,
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub execution_time: Option<f64>,
    pub message: Option<String>,
}

#[derive(Debug)]
pub struct LiveState {
    pub summary: RunSummary,
    pub nodes: BTreeMap<String, Status>,
    pub runs: HashMap<String, NodeRun>,
    pending_nodes: BTreeMap<String, Status>,
    pending_log: Vec<String>,
    pending_summary: bool,
    log: VecDeque<String>,
    /// Per log line, the node its event was about (continuation lines included).
    log_nodes: VecDeque<Option<String>>,
    /// The log as parsed lines, one per event (ruling 13).
    lines: VecDeque<LogLine>,
    /// The seq of the last update taken for this run.
    pub seq: u64,
    pub invocation_id: Option<String>,
    pub completed: bool,
    /// Error-level messages no node claimed (freshness reports a failed query this way).
    pub stray_errors: Vec<String>,
}

impl LiveState {
    pub fn new(summary: RunSummary) -> Self {
        Self {
            summary,
            nodes: BTreeMap::new(),
            runs: HashMap::new(),
            pending_nodes: BTreeMap::new(),
            pending_log: Vec::new(),
            pending_summary: true,
            log: VecDeque::new(),
            log_nodes: VecDeque::new(),
            lines: VecDeque::new(),
            seq: 0,
            invocation_id: None,
            completed: false,
            stray_errors: Vec::new(),
        }
    }

    /// A line that isn't a dbt event: dbt's stderr or loupe's own word on why the run stopped.
    /// Stored as error, since that is all these ever say.
    pub fn push_log(&mut self, line: String) {
        self.push_line(LogLine {
            level: "error".into(),
            message: line.clone(),
            ..Default::default()
        });
        self.push_node_log(line, None);
    }

    fn push_line(&mut self, l: LogLine) {
        if self.lines.len() >= LOG_CAP {
            self.lines.pop_front();
        }
        self.lines.push_back(l);
    }

    fn push_node_log(&mut self, line: String, node: Option<String>) {
        if self.log.len() >= LOG_CAP {
            self.log.pop_front();
            self.log_nodes.pop_front();
        }
        self.log.push_back(line.clone());
        self.log_nodes.push_back(node);
        self.pending_log.push(line);
    }

    fn set_node(&mut self, id: &str, status: &str) {
        if self.nodes.get(id).map(String::as_str) != Some(status) {
            self.nodes.insert(id.to_string(), status.to_string());
            self.pending_nodes
                .insert(id.to_string(), status.to_string());
        }
    }

    /// Final status from run_results.json, which wins over what the events said.
    pub fn set_final(&mut self, id: &str, status: &str) {
        self.set_node(id, status);
    }

    pub fn set_status(&mut self, status: &str) {
        self.summary.status = status.to_string();
        self.pending_summary = true;
    }

    pub fn apply(&mut self, line: Line) {
        if let Some(ll) = line.log_line() {
            self.push_line(ll);
        }
        if self.invocation_id.is_none() {
            self.invocation_id = line.invocation_id;
        }
        if let Some(t) = line.total {
            if self.summary.total != Some(t) {
                self.summary.total = Some(t);
                self.pending_summary = true;
            }
        }
        for l in line.log {
            self.push_node_log(l, line.node.clone());
        }
        match line.event {
            Event::NodeStarted(ni) => {
                let r = self.runs.entry(ni.unique_id.clone()).or_default();
                r.name = ni.node_name;
                r.resource_type = ni.resource_type;
                if r.started_at.is_none() && !ni.node_started_at.is_empty() {
                    r.started_at = Some(ni.node_started_at);
                }
                if r.status.is_empty() || r.status == "running" {
                    r.status = "running".into();
                    self.set_node(&ni.unique_id, "running");
                }
            }
            Event::NodeFinished {
                info,
                status,
                execution_time,
            } => {
                let r = self.runs.entry(info.unique_id.clone()).or_default();
                r.name = info.node_name;
                r.resource_type = info.resource_type;
                if !info.node_started_at.is_empty() {
                    r.started_at = Some(info.node_started_at);
                }
                if !info.node_finished_at.is_empty() {
                    r.finished_at = Some(info.node_finished_at);
                }
                r.execution_time = execution_time;
                r.status = status.clone();
                self.set_node(&info.unique_id, &status);
            }
            Event::NodeError { unique_id, message } => {
                let r = self.runs.entry(unique_id).or_default();
                if r.message.is_none() {
                    r.message = Some(message);
                }
            }
            Event::CommandCompleted => self.completed = true,
            Event::Other if line.json && line.level == "error" => {
                self.stray_errors.push(line.msg);
            }
            Event::ShowNode { .. } | Event::Other => {}
        }
    }

    pub fn counts(&self) -> BTreeMap<String, u32> {
        let mut m = BTreeMap::new();
        for s in self.nodes.values() {
            *m.entry(s.clone()).or_insert(0) += 1;
        }
        m
    }

    /// Takes everything pending as one update. None when nothing changed (unless `finished`).
    pub fn take_update(&mut self, seq: &AtomicU64, finished: bool) -> Option<RunUpdate> {
        if !finished
            && !self.pending_summary
            && self.pending_nodes.is_empty()
            && self.pending_log.is_empty()
        {
            return None;
        }
        self.summary.counts = self.counts();
        self.seq = seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.pending_summary = false;
        Some(RunUpdate {
            project_id: self.summary.project_id,
            run_id: self.summary.id,
            seq: self.seq,
            nodes: std::mem::take(&mut self.pending_nodes),
            log: std::mem::take(&mut self.pending_log),
            summary: self.summary.clone(),
            finished,
        })
    }

    /// The full current state, for pages opened mid-run. Includes changes not yet flushed, so the
    /// UI can drop any update with `seq <=` this one.
    pub fn snapshot(&self) -> LiveRun {
        let mut summary = self.summary.clone();
        summary.counts = self.counts();
        let skip = self.log.len().saturating_sub(LOG_TAIL);
        LiveRun {
            summary,
            nodes: self.nodes.clone(),
            log_tail: self.log.iter().skip(skip).cloned().collect(),
            seq: self.seq,
        }
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.log.iter().cloned().collect()
    }

    /// Aligned with [`Self::log_lines`].
    pub fn log_nodes(&self) -> Vec<Option<String>> {
        self.log_nodes.iter().cloned().collect()
    }

    /// The parsed log, one entry per event.
    pub fn parsed_lines(&self) -> Vec<LogLine> {
        self.lines.iter().cloned().collect()
    }

    /// Nodes still running when the run ended (cancel or crash) become skipped.
    pub fn close_in_flight(&mut self) {
        let running: Vec<String> = self
            .nodes
            .iter()
            .filter(|(_, s)| s.as_str() == "running")
            .map(|(k, _)| k.clone())
            .collect();
        for id in running {
            self.set_node(&id, "skipped");
            if let Some(r) = self.runs.get_mut(&id) {
                r.status = "skipped".into();
                r.message.get_or_insert_with(|| STOPPED.into());
            }
        }
    }

    /// Node results from the events alone (used when run_results.json is missing or stale).
    pub fn event_results(&self) -> Vec<NodeResult> {
        let mut v: Vec<NodeResult> = self
            .runs
            .iter()
            .filter(|(id, _)| self.nodes.contains_key(*id))
            .map(|(id, r)| NodeResult {
                unique_id: id.clone(),
                name: r.name.clone(),
                resource_type: r.resource_type.clone(),
                status: r.status.clone(),
                thread: None,
                started_at: r.started_at.clone(),
                completed_at: r.finished_at.clone(),
                execution_time: r.execution_time,
                message: r.message.clone(),
                failures: None,
            })
            .collect();
        v.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.unique_id.cmp(&b.unique_id))
        });
        v
    }
}

#[cfg(test)]
mod tests {
    use super::super::log::parse_line;
    use super::*;

    pub fn summary() -> RunSummary {
        RunSummary {
            id: 1,
            change_build: None,
            project_id: 1,
            command: "build".into(),
            target: None,
            deferred: false,
            status: "running".into(),
            started_at: None,
            finished_at: None,
            counts: BTreeMap::new(),
            total: None,
            source: "local".into(),
            git_sha: None,
            git_branch: None,
            first_failure: None,
        }
    }

    fn replay(fixture: &str) -> LiveState {
        let mut s = LiveState::new(summary());
        for l in fixture.lines() {
            s.apply(parse_line(l));
        }
        s
    }

    #[test]
    fn fixture_statuses_and_counts() {
        let s = replay(include_str!("../../tests/fixtures/build_json.log"));
        assert_eq!(s.nodes.len(), 7);
        assert_eq!(s.nodes["model.v2demo.a"], "success");
        assert_eq!(s.nodes["test.v2demo.unique_c_id.549b5a6e6d"], "fail");
        let c = s.counts();
        assert_eq!(c["success"], 3);
        assert_eq!(c["pass"], 3);
        assert_eq!(c["fail"], 1);
        assert_eq!(s.summary.total, Some(7));
        assert!(s.completed);
        assert!(s.invocation_id.is_some());
        assert!(s.log_lines().iter().any(|l| l.contains("Finished 'build'")));
    }

    #[test]
    fn skipped_nodes_and_error_messages() {
        let s = replay(include_str!("../../tests/fixtures/build_skip_json.log"));
        assert_eq!(s.nodes["model.v2demo.a"], "error");
        assert_eq!(s.nodes["model.v2demo.b"], "skipped");
        assert_eq!(s.nodes["test.v2demo.unique_b_id.fd91545187"], "skipped");
        let a = &s.runs["model.v2demo.a"];
        assert!(a
            .message
            .as_deref()
            .unwrap()
            .starts_with("Database Error in model a"));
        let results = s.event_results();
        assert_eq!(results.len(), 7);
    }

    #[test]
    fn parsed_lines_carry_level_code_and_node() {
        let mut s = replay(include_str!("../../tests/fixtures/build_skip_json.log"));
        let lines = s.parsed_lines();
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|l| l.level != "debug"));
        let err = lines
            .iter()
            .find(|l| l.level == "error" && l.unique_id.as_deref() == Some("model.v2demo.a"))
            .expect("the model's error event");
        assert!(err.code.is_some());
        assert!(err.ts.is_some());
        // one parsed line per event, however many raw lines its message has
        assert!(lines.len() <= s.log_lines().len());
        s.push_log("dbt exited with code 1 before it finished.".into());
        let last = s.parsed_lines().pop().unwrap();
        assert_eq!((last.level.as_str(), last.code), ("error", None));
    }

    #[test]
    fn updates_merge_node_changes() {
        let seq = AtomicU64::new(0);
        let mut s = LiveState::new(summary());
        let first = s.take_update(&seq, false).unwrap(); // initial summary
        assert_eq!(first.seq, 1);
        assert!(s.take_update(&seq, false).is_none(), "nothing pending");
        for l in include_str!("../../tests/fixtures/build_json.log").lines() {
            s.apply(parse_line(l));
        }
        let u = s.take_update(&seq, false).unwrap();
        // running then success for the same node collapses into its final status
        assert_eq!(u.nodes.len(), 7);
        assert_eq!(u.nodes["model.v2demo.c"], "success");
        assert!(!u.log.is_empty());
        assert_eq!(u.seq, 2);
        assert_eq!(s.snapshot().seq, 2);
        assert!(s.take_update(&seq, false).is_none());
        assert!(s.take_update(&seq, true).unwrap().finished);
    }
}
