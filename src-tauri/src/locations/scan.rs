//! The location scan (plan Task 8, locations spec §2, ruling 11): find
//! `run/invocations/*.parquet` and `run/results/*.parquet` at any depth, read new files with the
//! parquet row API and turn invocations plus results into imported runs.
//!
//! Everything here is blocking and store-free: the caller filters out files it has seen,
//! asks [`plan`] what to import and which files are fully used, then stores both.
//! Schema verified on dbt 2.0.18: `cli_args` is `LIST<UTF8>`, `ingested_at` is
//! `TIMESTAMP_MICROS` UTC, `timing` is JSON text like run_results.json's.

use crate::types::NodeResult;
use chrono::{DateTime, SecondsFormat, Utc};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Only these commands become runs (locations spec D3); parse, compile, ls and the rest are
/// skipped.
pub const IMPORTED: [&str; 5] = ["build", "run", "test", "seed", "snapshot"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Invocations,
    Results,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRef {
    pub path: PathBuf,
    pub kind: FileKind,
    pub size: i64,
    /// Unix seconds.
    pub mtime: i64,
}

/// Every `run/invocations/*.parquet` and `run/results/*.parquet` below `root`, at any depth,
/// skipping hidden folders.
pub fn find_files(root: &Path) -> Vec<FileRef> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(root).into_iter().filter_entry(|e| {
        e.depth() == 0
            || !(e.file_type().is_dir() && e.file_name().to_string_lossy().starts_with('.'))
    });
    for e in walker.flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("parquet") {
            continue;
        }
        let parent = p.parent();
        let dir = parent.and_then(|d| d.file_name()).and_then(|n| n.to_str());
        let run = parent
            .and_then(Path::parent)
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str());
        let kind = match (run, dir) {
            (Some("run"), Some("invocations")) => FileKind::Invocations,
            (Some("run"), Some("results")) => FileKind::Results,
            _ => continue,
        };
        let Ok(meta) = e.metadata() else { continue };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(FileRef {
            path: p.to_path_buf(),
            kind,
            size: meta.len() as i64,
            mtime,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Invocation {
    pub invocation_id: String,
    pub command: String,
    pub status: String,
    pub selector: Option<String>,
    pub target_name: Option<String>,
    pub git_sha: Option<String>,
    pub git_branch: Option<String>,
    pub elapsed_secs: Option<f64>,
    /// RFC 3339.
    pub ingested_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResultRow {
    pub invocation_id: String,
    pub unique_id: String,
    pub status: String,
    pub message: Option<String>,
    pub failures: Option<u32>,
    pub execution_time: Option<f64>,
    pub thread_id: Option<String>,
    pub timing: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FileData {
    Invocations(Vec<Invocation>),
    Results(Vec<ResultRow>),
}

fn micros_rfc3339(us: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_micros(us)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn for_each_row(path: &Path, mut f: impl FnMut(&[(String, Field)])) -> Result<(), String> {
    let name = path.display();
    let file = std::fs::File::open(path).map_err(|e| format!("Could not open {name}: {e}"))?;
    let reader =
        SerializedFileReader::new(file).map_err(|e| format!("Could not read {name}: {e}"))?;
    let rows = reader
        .get_row_iter(None)
        .map_err(|e| format!("Could not read {name}: {e}"))?;
    for row in rows {
        let row = row.map_err(|e| format!("Could not read {name}: {e}"))?;
        let cols: Vec<(String, Field)> = row
            .get_column_iter()
            .map(|(n, v)| (n.clone(), v.clone()))
            .collect();
        f(&cols);
    }
    Ok(())
}

fn str_of(f: &Field) -> Option<String> {
    match f {
        Field::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn f64_of(f: &Field) -> Option<f64> {
    match f {
        Field::Double(x) => Some(*x),
        Field::Float(x) => Some(*x as f64),
        Field::Long(x) => Some(*x as f64),
        Field::Int(x) => Some(*x as f64),
        _ => None,
    }
}

fn ts_of(f: &Field) -> Option<String> {
    match f {
        Field::TimestampMicros(us) => micros_rfc3339(*us),
        Field::TimestampMillis(ms) => micros_rfc3339(ms * 1000),
        Field::Long(us) => micros_rfc3339(*us),
        Field::Str(s) => Some(s.clone()),
        _ => None,
    }
}

/// Reads a file by its kind. An unexpected schema (no invocation_id) is an error, so the file is
/// counted as skipped and never marked as seen.
pub fn read_file(f: &FileRef) -> Result<FileData, String> {
    let mut bad = false;
    let data = match f.kind {
        FileKind::Invocations => {
            let mut out = Vec::new();
            for_each_row(&f.path, |cols| {
                let mut inv = Invocation::default();
                for (n, v) in cols {
                    match n.as_str() {
                        "invocation_id" => inv.invocation_id = str_of(v).unwrap_or_default(),
                        "command" => inv.command = str_of(v).unwrap_or_default(),
                        "status" => inv.status = str_of(v).unwrap_or_default(),
                        "selector" => inv.selector = str_of(v).filter(|s| !s.is_empty()),
                        "target_name" => inv.target_name = str_of(v),
                        "git_sha" => inv.git_sha = str_of(v),
                        "git_branch" => inv.git_branch = str_of(v),
                        "elapsed_secs" => inv.elapsed_secs = f64_of(v),
                        "ingested_at" => inv.ingested_at = ts_of(v),
                        _ => {}
                    }
                }
                if inv.invocation_id.is_empty() {
                    bad = true;
                } else {
                    out.push(inv);
                }
            })?;
            FileData::Invocations(out)
        }
        FileKind::Results => {
            let mut out = Vec::new();
            for_each_row(&f.path, |cols| {
                let mut r = ResultRow::default();
                for (n, v) in cols {
                    match n.as_str() {
                        "invocation_id" => r.invocation_id = str_of(v).unwrap_or_default(),
                        "unique_id" => r.unique_id = str_of(v).unwrap_or_default(),
                        "status" => r.status = str_of(v).unwrap_or_default(),
                        "message" => r.message = str_of(v).filter(|m| !m.is_empty()),
                        "failures" => {
                            r.failures = f64_of(v).filter(|f| *f >= 0.0).map(|f| f as u32)
                        }
                        "execution_time" => r.execution_time = f64_of(v),
                        "thread_id" => r.thread_id = str_of(v),
                        "timing" => r.timing = str_of(v),
                        _ => {}
                    }
                }
                if r.invocation_id.is_empty() || r.unique_id.is_empty() {
                    bad = true;
                } else {
                    out.push(r);
                }
            })?;
            FileData::Results(out)
        }
    };
    if bad {
        return Err(format!(
            "{} has an unexpected schema (no invocation_id or unique_id).",
            f.path.display()
        ));
    }
    Ok(data)
}

/// Node start and end from the `timing` JSON: the `execute` entry, else `compile` (the same
/// rule as run_results.json).
pub fn timing_span(timing: Option<&str>) -> (Option<String>, Option<String>) {
    #[derive(serde::Deserialize)]
    struct T {
        name: String,
        started_at: Option<String>,
        completed_at: Option<String>,
    }
    let Some(list) = timing.and_then(|t| serde_json::from_str::<Vec<T>>(t).ok()) else {
        return (None, None);
    };
    let pick = list
        .iter()
        .find(|t| t.name == "execute")
        .or_else(|| list.iter().find(|t| t.name == "compile"));
    match pick {
        Some(t) => (t.started_at.clone(), t.completed_at.clone()),
        None => (None, None),
    }
}

/// What a scan imports and which files it may remember as fully used.
#[derive(Debug, Default)]
pub struct Plan {
    /// Importable invocations not yet stored, each with its results.
    pub runs: Vec<(Invocation, Vec<ResultRow>)>,
    /// Results for an invocation whose metadata file may already be marked done.
    pub updates: Vec<(String, Vec<ResultRow>)>,
    /// Files whose rows are all accounted for (ruling 11): an invocation file once each of its
    /// invocations is skipped, stored or has results here; a results file once each of its
    /// invocations is known.
    pub done: Vec<FileRef>,
}

/// Joins the files read in this scan. `stored(invocation_id)`: already imported earlier.
pub fn plan(files: Vec<(FileRef, FileData)>, stored: impl Fn(&str) -> bool) -> Plan {
    let mut invs: HashMap<String, Invocation> = HashMap::new();
    let mut results: HashMap<String, Vec<ResultRow>> = HashMap::new();
    for (_, d) in &files {
        match d {
            FileData::Invocations(v) => {
                for i in v {
                    invs.insert(i.invocation_id.clone(), i.clone());
                }
            }
            FileData::Results(v) => {
                for r in v {
                    results
                        .entry(r.invocation_id.clone())
                        .or_default()
                        .push(r.clone());
                }
            }
        }
    }
    let importable = |i: &Invocation| IMPORTED.contains(&i.command.as_str());
    let mut out = Plan::default();
    let mut ids: Vec<&String> = invs.keys().collect();
    ids.sort();
    for id in ids {
        let inv = &invs[id];
        if importable(inv) && !stored(id) {
            if let Some(r) = results.get(id) {
                out.runs.push((inv.clone(), r.clone()));
            }
        }
    }
    out.updates = results.into_iter().filter(|(id, _)| stored(id)).collect();
    let imported: HashSet<&str> = out
        .runs
        .iter()
        .map(|(i, _)| i.invocation_id.as_str())
        .collect();
    for (f, d) in &files {
        let complete = match d {
            FileData::Invocations(v) => v.iter().all(|i| {
                !importable(i)
                    || stored(&i.invocation_id)
                    || imported.contains(i.invocation_id.as_str())
            }),
            FileData::Results(v) => v
                .iter()
                .all(|r| invs.contains_key(&r.invocation_id) || stored(&r.invocation_id)),
        };
        if complete {
            out.done.push(f.clone());
        }
    }
    out
}

/// The run's `command` as the runs table shows it: dbt's command plus its selector.
pub fn display_command(inv: &Invocation) -> String {
    match &inv.selector {
        Some(s) => format!("{} --select {s}", inv.command),
        None => inv.command.clone(),
    }
}

/// `ingested_at - elapsed_secs`, the run's start.
pub fn started_at(inv: &Invocation) -> Option<String> {
    let end = crate::util::parse_ts(inv.ingested_at.as_deref()?)?;
    let secs = inv.elapsed_secs.unwrap_or(0.0);
    let start = end - chrono::Duration::microseconds((secs * 1e6) as i64);
    Some(start.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// The run's status in loupe's words.
pub fn run_status(inv: &Invocation, results: &[NodeResult]) -> String {
    let failed = results
        .iter()
        .any(|r| matches!(r.status.as_str(), "error" | "fail" | "runtime error"));
    if inv.status.eq_ignore_ascii_case("success") && !failed {
        "success".into()
    } else {
        "error".into()
    }
}

/// NodeResults for one invocation. `name_of(unique_id)` gives (name, resource_type) from the
/// current index, else the id's last segment and first part are used.
pub fn node_results(
    rows: &[ResultRow],
    name_of: impl Fn(&str) -> Option<(String, String)>,
) -> Vec<NodeResult> {
    let out: Vec<NodeResult> = rows
        .iter()
        .map(|r| {
            let (started_at, completed_at) = timing_span(r.timing.as_deref());
            let (name, resource_type) = name_of(&r.unique_id).unwrap_or_else(|| {
                (
                    r.unique_id.rsplit('.').next().unwrap_or("").to_string(),
                    r.unique_id.split('.').next().unwrap_or("").to_string(),
                )
            });
            NodeResult {
                unique_id: r.unique_id.clone(),
                name,
                resource_type,
                status: r.status.to_lowercase(),
                thread: r.thread_id.clone(),
                started_at,
                completed_at,
                execution_time: r.execution_time,
                message: r.message.clone(),
                failures: r.failures,
            }
        })
        .collect();
    reconcile(out)
}

/// A later timed attempt wins. For equal or missing times prefer failures, then break
/// ties by content so changing file order or repeating a scan cannot change history.
pub fn reconcile(rows: Vec<NodeResult>) -> Vec<NodeResult> {
    fn rank(r: &NodeResult) -> (Option<DateTime<Utc>>, bool, String) {
        let at = r
            .completed_at
            .as_deref()
            .and_then(crate::util::parse_ts)
            .or_else(|| r.started_at.as_deref().and_then(crate::util::parse_ts));
        (
            at,
            matches!(r.status.as_str(), "error" | "fail" | "runtime error"),
            serde_json::to_string(r).unwrap_or_default(),
        )
    }
    let mut best = HashMap::new();
    for row in rows {
        match best.entry(row.unique_id.clone()) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(row);
            }
            std::collections::hash_map::Entry::Occupied(mut slot) => {
                if slot.get() != &row && rank(&row) > rank(slot.get()) {
                    slot.insert(row);
                }
            }
        }
    }
    let mut out: Vec<_> = best.into_values().collect();
    out.sort_by(|a, b| {
        a.started_at
            .cmp(&b.started_at)
            .then_with(|| a.unique_id.cmp(&b.unique_id))
    });
    out
}

/// Writes dbt 2.0.18-shaped metadata parquet files; used by tests.
#[cfg(test)]
pub mod fixture {
    use arrow::array::{
        ArrayRef, Float64Array, Int32Array, ListBuilder, StringArray, StringBuilder,
        TimestampMicrosecondArray,
    };
    use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
    use arrow::record_batch::RecordBatch;
    use parquet::arrow::ArrowWriter;
    use std::path::Path;
    use std::sync::Arc;

    pub struct Inv<'a> {
        pub id: &'a str,
        pub command: &'a str,
        pub ingested_us: i64,
        pub elapsed: f64,
    }

    pub fn invocations(path: &Path, invs: &[Inv]) {
        let schema = Arc::new(Schema::new(vec![
            Field::new("invocation_id", DataType::Utf8, false),
            Field::new("command", DataType::Utf8, false),
            Field::new("status", DataType::Utf8, false),
            Field::new("selector", DataType::Utf8, true),
            Field::new(
                "cli_args",
                DataType::List(Arc::new(Field::new("item", DataType::Utf8, true))),
                false,
            ),
            Field::new("target_name", DataType::Utf8, true),
            Field::new("git_sha", DataType::Utf8, true),
            Field::new("git_branch", DataType::Utf8, true),
            Field::new("elapsed_secs", DataType::Float64, true),
            Field::new("node_count", DataType::Int32, true),
            Field::new("dbt_version", DataType::Utf8, false),
            Field::new(
                "ingested_at",
                DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
                false,
            ),
        ]));
        let mut args = ListBuilder::new(StringBuilder::new());
        for i in invs {
            args.values().append_value("dbt");
            args.values().append_value(i.command);
            args.append(true);
        }
        let n = invs.len();
        let cols: Vec<ArrayRef> = vec![
            Arc::new(StringArray::from_iter_values(invs.iter().map(|i| i.id))),
            Arc::new(StringArray::from_iter_values(
                invs.iter().map(|i| i.command),
            )),
            Arc::new(StringArray::from_iter_values(
                invs.iter().map(|_| "success"),
            )),
            Arc::new(StringArray::from(vec![Some("tag:x"); n])),
            Arc::new(args.finish()),
            Arc::new(StringArray::from(vec![Some("prod"); n])),
            Arc::new(StringArray::from(vec![Some("abc123"); n])),
            Arc::new(StringArray::from(vec![Some("main"); n])),
            Arc::new(Float64Array::from_iter_values(
                invs.iter().map(|i| i.elapsed),
            )),
            Arc::new(Int32Array::from(vec![Some(2); n])),
            Arc::new(StringArray::from_iter_values(invs.iter().map(|_| "2.0.18"))),
            Arc::new(
                TimestampMicrosecondArray::from_iter_values(invs.iter().map(|i| i.ingested_us))
                    .with_timezone("UTC"),
            ),
        ];
        write(path, schema, cols);
    }

    /// (invocation_id, unique_id, status, timing json)
    pub fn results(path: &Path, rows: &[(&str, &str, &str, &str)]) {
        let schema = Arc::new(Schema::new(vec![
            Field::new("invocation_id", DataType::Utf8, false),
            Field::new("unique_id", DataType::Utf8, false),
            Field::new("status", DataType::Utf8, false),
            Field::new("message", DataType::Utf8, true),
            Field::new("execution_time", DataType::Float64, true),
            Field::new("thread_id", DataType::Utf8, true),
            Field::new("timing", DataType::Utf8, true),
            Field::new(
                "ingested_at",
                DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
                false,
            ),
        ]));
        let n = rows.len();
        let cols: Vec<ArrayRef> = vec![
            Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.0))),
            Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.1))),
            Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.2))),
            Arc::new(StringArray::from(vec![None::<&str>; n])),
            Arc::new(Float64Array::from(vec![Some(0.5); n])),
            Arc::new(StringArray::from(vec![Some("Thread-1"); n])),
            Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.3))),
            Arc::new(
                TimestampMicrosecondArray::from(vec![1_765_000_000_000_000; n])
                    .with_timezone("UTC"),
            ),
        ];
        write(path, schema, cols);
    }

    fn write(path: &Path, schema: Arc<Schema>, cols: Vec<ArrayRef>) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let batch = RecordBatch::try_new(schema.clone(), cols).unwrap();
        let file = std::fs::File::create(path).unwrap();
        let mut w = ArrowWriter::try_new(file, schema, None).unwrap();
        w.write(&batch).unwrap();
        w.close().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;

    const T: &str = r#"[{"name":"compile","started_at":"2026-12-11T06:33:30.700Z","completed_at":"2026-12-11T06:33:30.750Z"},{"name":"execute","started_at":"2026-12-11T06:33:30.754Z","completed_at":"2026-12-11T06:33:30.768Z"}]"#;

    #[test]
    fn timing_extraction() {
        assert_eq!(
            timing_span(Some(T)),
            (
                Some("2026-12-11T06:33:30.754Z".into()),
                Some("2026-12-11T06:33:30.768Z".into())
            )
        );
        let compile_only = r#"[{"name":"compile","started_at":"a","completed_at":"b"}]"#;
        assert_eq!(
            timing_span(Some(compile_only)),
            (Some("a".into()), Some("b".into()))
        );
        assert_eq!(timing_span(Some("[]")), (None, None));
        assert_eq!(timing_span(Some("not json")), (None, None));
        assert_eq!(timing_span(None), (None, None));
    }

    #[test]
    fn read_back_fixture_files() {
        let t = tempfile::tempdir().unwrap();
        let ip = t.path().join("pod-a/run/invocations/v1_0.parquet");
        invocations(
            &ip,
            &[Inv {
                id: "i1",
                command: "build",
                ingested_us: 1_765_434_810_939_411,
                elapsed: 0.5,
            }],
        );
        let rp = t.path().join("pod-a/run/results/v1_0.parquet");
        results(&rp, &[("i1", "model.p.a", "success", T)]);
        std::fs::create_dir_all(t.path().join(".hidden/run/results")).unwrap();
        std::fs::copy(&rp, t.path().join(".hidden/run/results/x.parquet")).unwrap();
        std::fs::write(t.path().join("pod-a/run/other.parquet"), b"x").unwrap();

        let files = find_files(t.path());
        assert_eq!(files.len(), 2, "hidden folders and other folders skipped");
        let FileData::Invocations(inv) = read_file(&files[0]).unwrap() else {
            panic!("invocations first")
        };
        assert_eq!(inv[0].invocation_id, "i1");
        assert_eq!(inv[0].selector.as_deref(), Some("tag:x"));
        assert_eq!(inv[0].git_branch.as_deref(), Some("main"));
        assert_eq!(
            inv[0].ingested_at.as_deref(),
            Some("2025-12-11T06:33:30.939Z")
        );
        assert_eq!(
            started_at(&inv[0]).as_deref(),
            Some("2025-12-11T06:33:30.439Z")
        );
        assert_eq!(display_command(&inv[0]), "build --select tag:x");
        let FileData::Results(res) = read_file(&files[1]).unwrap() else {
            panic!("results second")
        };
        assert_eq!(res[0].unique_id, "model.p.a");
        assert_eq!(res[0].thread_id.as_deref(), Some("Thread-1"));

        let bad = FileRef {
            path: t.path().join("pod-a/run/other.parquet"),
            kind: FileKind::Results,
            size: 1,
            mtime: 0,
        };
        assert!(read_file(&bad).is_err());
    }

    fn inv(id: &str, command: &str) -> Invocation {
        Invocation {
            invocation_id: id.into(),
            command: command.into(),
            status: "success".into(),
            ..Default::default()
        }
    }

    fn res(id: &str) -> ResultRow {
        ResultRow {
            invocation_id: id.into(),
            unique_id: "model.p.a".into(),
            status: "success".into(),
            ..Default::default()
        }
    }

    fn fref(name: &str, kind: FileKind) -> FileRef {
        FileRef {
            path: PathBuf::from(name),
            kind,
            size: 1,
            mtime: 1,
        }
    }

    #[test]
    fn plan_joins_and_holds_back_incomplete_files() {
        let files = vec![
            (
                fref("i1", FileKind::Invocations),
                FileData::Invocations(vec![inv("a", "build"), inv("p", "parse")]),
            ),
            (
                fref("i2", FileKind::Invocations),
                FileData::Invocations(vec![inv("b", "run")]),
            ),
            (
                fref("r1", FileKind::Results),
                FileData::Results(vec![res("a")]),
            ),
            (
                fref("r2", FileKind::Results),
                FileData::Results(vec![res("z")]),
            ),
        ];
        let p = plan(files, |_| false);
        assert_eq!(p.runs.len(), 1);
        assert_eq!(p.runs[0].0.invocation_id, "a");
        let done: Vec<&str> = p.done.iter().map(|f| f.path.to_str().unwrap()).collect();
        // i2: b has no results yet; r2: its invocation is unknown
        assert_eq!(done, vec!["i1", "r1"]);

        // b already stored: its file is done, nothing imported again
        let p = plan(
            vec![(
                fref("i2", FileKind::Invocations),
                FileData::Invocations(vec![inv("b", "run")]),
            )],
            |id| id == "b",
        );
        assert!(p.runs.is_empty());
        assert_eq!(p.done.len(), 1);
    }

    #[test]
    fn retries_are_order_independent() {
        let mut a = res("a");
        a.timing = Some(T.into());
        a.status = "error".into();
        let mut b = a.clone();
        b.status = "success".into();
        for rows in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
            let nodes = node_results(&rows, |_| None);
            assert_eq!(nodes.len(), 1);
            assert_eq!(nodes[0].status, "error");
        }
        b.timing = Some(T.replace("2026", "2027"));
        assert_eq!(node_results(&[b, a], |_| None)[0].status, "success");
    }

    #[test]
    fn statuses_and_names() {
        let rows = vec![
            ResultRow {
                status: "Error".into(),
                timing: Some(T.into()),
                ..res("a")
            },
            ResultRow {
                unique_id: "test.p.t.123".into(),
                ..res("a")
            },
        ];
        let out = node_results(&rows, |u| {
            (u == "model.p.a").then(|| ("a_name".to_string(), "model".to_string()))
        });
        let a = out.iter().find(|r| r.unique_id == "model.p.a").unwrap();
        assert_eq!(a.name, "a_name");
        assert_eq!(a.status, "error");
        assert_eq!(a.started_at.as_deref(), Some("2026-12-11T06:33:30.754Z"));
        let t = out.iter().find(|r| r.unique_id == "test.p.t.123").unwrap();
        assert_eq!((t.name.as_str(), t.resource_type.as_str()), ("123", "test"));
        assert_eq!(run_status(&inv("a", "build"), &out), "error");
    }
}
