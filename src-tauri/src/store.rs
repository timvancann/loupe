//! SQLite: projects, runs, node results, query history, dbt version cache.
//! One connection behind a mutex, only ever used inside `spawn_blocking` (via [`Store::call`]).

use crate::types::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const LOG_CAP: usize = 5000;
pub const QUERY_HISTORY_CAP: i64 = 100;
/// `runs.source` of runs loupe started or imported from the project's own target/.
pub const LOCAL: &str = "local";

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub id: ProjectId,
    pub path: String,
    pub name: String,
    pub target: Option<String>,
    pub defer_path: Option<String>,
    pub defer_enabled: bool,
}

pub struct NewRun<'a> {
    pub project_id: ProjectId,
    pub command: &'a str,
    pub target: Option<&'a str>,
    pub deferred: bool,
    pub status: &'a str,
    pub started_at: Option<&'a str>,
}

pub struct FinishedRun {
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: String,
    pub counts: BTreeMap<String, u32>,
    pub total: Option<u32>,
    pub exit_code: Option<i32>,
    pub git_commit: Option<String>,
    pub critical_path: Vec<String>,
    pub log: Vec<String>,
    /// Per log line, the node its event was about; empty when unknown, else as long as `log`.
    pub log_nodes: Vec<Option<String>>,
    pub invocation_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LatestStatus {
    pub status: NodeStatus,
}

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    target TEXT,
    defer_path TEXT,
    defer_enabled INTEGER NOT NULL DEFAULT 0,
    added_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    command TEXT NOT NULL,
    target TEXT,
    deferred INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    counts TEXT NOT NULL DEFAULT '{}',
    total INTEGER,
    exit_code INTEGER,
    git_commit TEXT,
    critical_path TEXT NOT NULL DEFAULT '[]',
    log TEXT NOT NULL DEFAULT '',
    invocation_id TEXT
);
CREATE INDEX IF NOT EXISTS runs_project ON runs(project_id, id);
CREATE INDEX IF NOT EXISTS runs_invocation ON runs(project_id, invocation_id);
CREATE TABLE IF NOT EXISTS node_results (
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    project_id INTEGER NOT NULL,
    unique_id TEXT NOT NULL,
    name TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    status TEXT NOT NULL,
    thread TEXT,
    started_at TEXT,
    completed_at TEXT,
    execution_time REAL,
    message TEXT
);
CREATE INDEX IF NOT EXISTS node_results_node ON node_results(project_id, unique_id, run_id);
CREATE INDEX IF NOT EXISTS node_results_run ON node_results(run_id);
CREATE TABLE IF NOT EXISTS queries (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    sql TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS queries_project ON queries(project_id, id);
CREATE TABLE IF NOT EXISTS dbt_versions (
    path TEXT PRIMARY KEY,
    mtime INTEGER NOT NULL,
    output TEXT NOT NULL
);
"#;

/// Numbered schema steps on top of `SCHEMA` (version 0). Step `i` brings `user_version` to
/// `i + 1`. Append only: never edit a step that has shipped.
const MIGRATIONS: &[&str] = &[
    // 1: Changes base, artifact locations, imported runs, Health results.
    r#"
    ALTER TABLE projects ADD COLUMN change_base TEXT;
    ALTER TABLE runs ADD COLUMN source TEXT NOT NULL DEFAULT 'local';
    ALTER TABLE runs ADD COLUMN external_id TEXT;
    ALTER TABLE runs ADD COLUMN git_branch TEXT;
    CREATE UNIQUE INDEX runs_external ON runs(project_id, source, external_id)
        WHERE external_id IS NOT NULL;
    CREATE TABLE health_checks (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        ran_at TEXT NOT NULL,
        status TEXT NOT NULL,
        payload_json TEXT NOT NULL,
        UNIQUE(project_id, kind)
    );
    CREATE TABLE artifact_locations (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        path TEXT NOT NULL,
        last_scan_at TEXT,
        last_scan_json TEXT,
        UNIQUE(project_id, name)
    );
    CREATE TABLE location_files (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        path TEXT NOT NULL,
        size INTEGER NOT NULL,
        mtime INTEGER NOT NULL,
        PRIMARY KEY(project_id, path)
    );
    "#,
    // 2: environment variable overrides, applied to every dbt command loupe starts.
    r#"
    CREATE TABLE env_overrides (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY(project_id, name)
    );
    "#,
    // 3: failing rows per test result (run_results `failures`); per log line, the node its event
    // was about (JSON array aligned with `log`).
    r#"
    ALTER TABLE node_results ADD COLUMN failures INTEGER;
    ALTER TABLE runs ADD COLUMN log_nodes TEXT;
    "#,
    // 4: console query stats for the SQL page's history: duration, row count, and whether the
    // rows filled the limit (so the count is a lower bound).
    r#"
    ALTER TABLE queries ADD COLUMN elapsed_ms INTEGER;
    ALTER TABLE queries ADD COLUMN row_count INTEGER;
    ALTER TABLE queries ADD COLUMN truncated INTEGER NOT NULL DEFAULT 0;
    "#,
    // 5: parsed log lines per run (ruling 13); query id, rows and bytes per result (ruling 15);
    // every freshness check per source table, local and imported (ruling 14).
    r#"
    CREATE TABLE log_lines (
        run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        project_id INTEGER NOT NULL,
        seq INTEGER NOT NULL,
        ts TEXT,
        level TEXT NOT NULL,
        code TEXT,
        event TEXT,
        unique_id TEXT,
        message TEXT NOT NULL,
        PRIMARY KEY(run_id, seq)
    );
    CREATE INDEX log_lines_level ON log_lines(project_id, level);
    ALTER TABLE node_results ADD COLUMN query_id TEXT;
    ALTER TABLE node_results ADD COLUMN rows_affected INTEGER;
    ALTER TABLE node_results ADD COLUMN bytes INTEGER;
    CREATE TABLE freshness_results (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        source TEXT NOT NULL,
        unique_id TEXT NOT NULL,
        name TEXT NOT NULL,
        checked_at TEXT NOT NULL,
        status TEXT NOT NULL,
        max_loaded_at TEXT,
        age_secs REAL,
        warn_after REAL,
        error_after REAL,
        UNIQUE(project_id, source, unique_id, checked_at)
    );
    "#,
    // 6: the My dev base (spec D9): when the project's my-dev manifest was taken, and from which
    // run. One row per project; each new snapshot replaces it, as it replaces the file.
    r#"
    CREATE TABLE my_dev_snapshots (
        project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
        taken_at TEXT NOT NULL,
        run_id INTEGER NOT NULL
    );
    "#,
    // 7: Compare with prod (compare spec D7): the latest compare per node, with the build its
    // dev side came from and the prod manifest it read. The payload is a types::DiffResult.
    r#"
    CREATE TABLE data_diffs (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        unique_id TEXT NOT NULL,
        dev_run_id INTEGER,
        prod_generated_at TEXT,
        ran_at TEXT NOT NULL,
        sample_pct INTEGER,
        payload_json TEXT NOT NULL,
        PRIMARY KEY(project_id, unique_id)
    );
    CREATE TABLE diff_ignored_columns (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        unique_id TEXT NOT NULL,
        column_name TEXT NOT NULL,
        PRIMARY KEY(project_id, unique_id, column_name)
    );
    "#,
    // Preserve the most recent complete sync when a later attempt fails.
    r#"
    ALTER TABLE artifact_locations ADD COLUMN last_success_at TEXT;
    UPDATE artifact_locations SET last_success_at = last_scan_at
    WHERE CASE WHEN json_valid(last_scan_json) THEN
        json_extract(last_scan_json, '$.skippedFiles') = 0
        AND json_extract(last_scan_json, '$.firstError') IS NULL END;
    "#,
    // 9: keep invocation failures separate from individual attempts. Revisit Parquet
    // files once to recover results previously marked seen before they were imported.
    r#"
    ALTER TABLE runs ADD COLUMN invocation_failed INTEGER;
    DELETE FROM location_files WHERE path LIKE '%.parquet';
    "#,
    // 10: keep the latest successful definition beyond run snapshot pruning.
    r#"
    CREATE TABLE built_nodes (
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        target TEXT NOT NULL, unique_id TEXT NOT NULL, run_id INTEGER NOT NULL,
        definition TEXT NOT NULL, PRIMARY KEY(project_id, target, unique_id)
    );
    "#,
];

/// Freshness checks kept per source table and source.
pub const FRESHNESS_KEEP: i64 = 60;

/// Brings a database at any earlier `user_version` up to date. Each step and its version bump
/// run in one transaction, so a failed step leaves the database at the previous version.
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let mut version: usize =
        c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    while version < MIGRATIONS.len() {
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(MIGRATIONS[version])?;
        tx.pragma_update(None, "user_version", (version + 1) as i64)?;
        tx.commit()?;
        version += 1;
    }
    Ok(())
}

fn db_err(e: rusqlite::Error) -> String {
    format!("loupe could not read or write its database: {e}")
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(db_err)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        Self::init(Connection::open_in_memory().map_err(db_err)?)
    }

    fn init(conn: Connection) -> Result<Self, String> {
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.execute_batch(SCHEMA).map_err(db_err)?;
        migrate(&conn).map_err(db_err)?;
        // Runs left running or queued by a previous session can never finish now.
        conn.execute(
            "UPDATE runs SET status = 'error', finished_at = COALESCE(finished_at, started_at)
             WHERE status IN ('running', 'queued')",
            [],
        )
        .map_err(db_err)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run `f` with the connection on the blocking pool.
    pub async fn call<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut c = conn.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut c)
        })
        .await
        .map_err(|e| format!("loupe hit an internal error: {e}"))?
        .map_err(db_err)
    }
}

// ---- projects ----

pub fn insert_project(
    c: &Connection,
    path: &str,
    name: &str,
) -> rusqlite::Result<Option<ProjectId>> {
    let n = c.execute(
        "INSERT OR IGNORE INTO projects (path, name, added_at) VALUES (?1, ?2, ?3)",
        params![path, name, crate::util::now()],
    )?;
    Ok((n > 0).then(|| c.last_insert_rowid()))
}

fn project_row(r: &rusqlite::Row) -> rusqlite::Result<ProjectRow> {
    Ok(ProjectRow {
        id: r.get(0)?,
        path: r.get(1)?,
        name: r.get(2)?,
        target: r.get(3)?,
        defer_path: r.get(4)?,
        defer_enabled: r.get::<_, i64>(5)? != 0,
    })
}

const PROJECT_COLS: &str = "id, path, name, target, defer_path, defer_enabled";

pub fn list_projects(c: &Connection) -> rusqlite::Result<Vec<ProjectRow>> {
    let mut st = c.prepare(&format!(
        "SELECT {PROJECT_COLS} FROM projects ORDER BY name, id"
    ))?;
    let rows = st.query_map([], project_row)?.collect();
    rows
}

pub fn get_project(c: &Connection, id: ProjectId) -> rusqlite::Result<Option<ProjectRow>> {
    c.query_row(
        &format!("SELECT {PROJECT_COLS} FROM projects WHERE id = ?1"),
        [id],
        project_row,
    )
    .optional()
}

pub fn delete_project(c: &Connection, id: ProjectId) -> rusqlite::Result<()> {
    c.execute("DELETE FROM projects WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_target(c: &Connection, id: ProjectId, target: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE projects SET target = ?2 WHERE id = ?1",
        params![id, target],
    )?;
    Ok(())
}

pub fn set_defer(
    c: &Connection,
    id: ProjectId,
    path: Option<&str>,
    enabled: bool,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE projects SET defer_path = ?2, defer_enabled = ?3 WHERE id = ?1",
        params![id, path, enabled as i64],
    )?;
    Ok(())
}

// ---- runs ----

pub fn insert_run(c: &Connection, r: &NewRun) -> rusqlite::Result<RunId> {
    c.execute(
        "INSERT INTO runs (project_id, command, target, deferred, status, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            r.project_id,
            r.command,
            r.target,
            r.deferred as i64,
            r.status,
            r.started_at
        ],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn mark_run_started(c: &Connection, id: RunId, started_at: &str) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE runs SET status = 'running', started_at = ?2 WHERE id = ?1",
        params![id, started_at],
    )?;
    Ok(())
}

/// Stores the finished run and its node results in one transaction.
pub fn finish_run(
    c: &mut Connection,
    id: RunId,
    project_id: ProjectId,
    f: &FinishedRun,
    results: &[NodeResult],
) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let start = f.log.len().saturating_sub(LOG_CAP);
    tx.execute(
        "UPDATE runs SET status = ?2, started_at = COALESCE(?3, started_at), finished_at = ?4,
            counts = ?5, total = ?6, exit_code = ?7, git_commit = ?8, critical_path = ?9,
            log = ?10, invocation_id = ?11, log_nodes = ?12
         WHERE id = ?1",
        params![
            id,
            f.status,
            f.started_at,
            f.finished_at,
            serde_json::to_string(&f.counts).unwrap_or_default(),
            f.total,
            f.exit_code,
            f.git_commit,
            serde_json::to_string(&f.critical_path).unwrap_or_default(),
            f.log[start..].join("\n"),
            f.invocation_id,
            // aligned with the stored lines, or nothing
            (f.log_nodes.len() == f.log.len())
                .then(|| serde_json::to_string(&f.log_nodes[start..]).unwrap_or_default()),
        ],
    )?;
    insert_node_results(&tx, id, project_id, results)?;
    tx.commit()
}

fn insert_node_results(
    c: &Connection,
    run_id: RunId,
    project_id: ProjectId,
    results: &[NodeResult],
) -> rusqlite::Result<()> {
    let mut st = c.prepare(
        "INSERT INTO node_results (run_id, project_id, unique_id, name, resource_type, status,
            thread, started_at, completed_at, execution_time, message, failures)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
    )?;
    for r in results {
        st.execute(params![
            run_id,
            project_id,
            r.unique_id,
            r.name,
            r.resource_type,
            r.status,
            r.thread,
            r.started_at,
            r.completed_at,
            r.execution_time,
            r.message,
            r.failures
        ])?;
    }
    Ok(())
}

const RUN_COLS: &str = "id, project_id, command, target, deferred, status, started_at, \
     finished_at, counts, total, source, git_commit, git_branch, \
     (SELECT f.unique_id || char(10) || f.name FROM node_results f WHERE f.run_id = runs.id \
        AND f.status IN ('error', 'fail', 'runtime error') \
        ORDER BY COALESCE(f.completed_at, '9999'), f.unique_id LIMIT 1)";

fn run_summary(r: &rusqlite::Row) -> rusqlite::Result<RunSummary> {
    let counts: String = r.get(8)?;
    let source: String = r.get(10)?;
    let imported = source != LOCAL;
    Ok(RunSummary {
        id: r.get(0)?,
        change_build: None,
        project_id: r.get(1)?,
        command: r.get(2)?,
        target: r.get(3)?,
        deferred: r.get::<_, i64>(4)? != 0,
        status: r.get(5)?,
        started_at: r.get(6)?,
        finished_at: r.get(7)?,
        counts: serde_json::from_str(&counts).unwrap_or_default(),
        total: r.get(9)?,
        git_sha: if imported { r.get(11)? } else { None },
        git_branch: if imported { r.get(12)? } else { None },
        // "<unique_id>\n<name>": neither holds a newline
        first_failure: r.get::<_, Option<String>>(13)?.and_then(|s| {
            let (unique_id, name) = s.split_once('\n')?;
            Some(FailureRef {
                unique_id: unique_id.to_string(),
                name: name.to_string(),
            })
        }),
        source,
    })
}

/// Local and imported runs, newest first by start time. Runs that haven't started (queued) sort
/// first; imported runs are inserted late but slot in by when they ran.
pub fn list_runs(
    c: &Connection,
    project_id: ProjectId,
    limit: u32,
) -> rusqlite::Result<Vec<RunSummary>> {
    let mut st = c.prepare(&format!(
        "SELECT {RUN_COLS} FROM runs WHERE project_id = ?1
         ORDER BY COALESCE(started_at, '9999') DESC, id DESC LIMIT ?2"
    ))?;
    let rows = st
        .query_map(params![project_id, limit], run_summary)?
        .collect();
    rows
}

/// The newest local run of a project (the run pill and project list never show imported runs).
pub fn latest_local_run(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<Option<RunSummary>> {
    c.query_row(
        &format!(
            "SELECT {RUN_COLS} FROM runs WHERE project_id = ?1 AND source = 'local'
             ORDER BY id DESC LIMIT 1"
        ),
        [project_id],
        run_summary,
    )
    .optional()
}

/// The newest local run of exactly this command in a project, with its stored log.
pub fn latest_run_of(
    c: &Connection,
    project_id: ProjectId,
    command: &str,
) -> rusqlite::Result<Option<RunRow>> {
    let id: Option<RunId> = c
        .query_row(
            "SELECT MAX(id) FROM runs WHERE project_id = ?1 AND command = ?2 AND source = 'local'",
            params![project_id, command],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    match id {
        Some(id) => get_run(c, id),
        None => Ok(None),
    }
}

/// The newest local run per project.
pub fn latest_runs(c: &Connection) -> rusqlite::Result<HashMap<ProjectId, RunSummary>> {
    let mut st = c.prepare(&format!(
        "SELECT {RUN_COLS} FROM runs WHERE id IN
           (SELECT MAX(id) FROM runs WHERE source = 'local' GROUP BY project_id)"
    ))?;
    let rows = st.query_map([], run_summary)?;
    let mut out = HashMap::new();
    for r in rows {
        let r = r?;
        out.insert(r.project_id, r);
    }
    Ok(out)
}

pub struct RunRow {
    pub summary: RunSummary,
    pub log: Vec<String>,
    /// Aligned with `log`, or empty for runs stored before loupe kept it.
    pub log_nodes: Vec<Option<String>>,
    pub critical_path: Vec<String>,
    pub git_commit: Option<String>,
}

pub fn get_run(c: &Connection, id: RunId) -> rusqlite::Result<Option<RunRow>> {
    c.query_row(
        &format!("SELECT {RUN_COLS}, log, critical_path, log_nodes FROM runs WHERE id = ?1"),
        [id],
        |r| {
            let log: String = r.get(14)?;
            let cp: String = r.get(15)?;
            let nodes: Option<String> = r.get(16)?;
            let log: Vec<String> = if log.is_empty() {
                vec![]
            } else {
                log.split('\n').map(String::from).collect()
            };
            let log_nodes: Vec<Option<String>> = nodes
                .and_then(|n| serde_json::from_str(&n).ok())
                .filter(|n: &Vec<Option<String>>| n.len() == log.len())
                .unwrap_or_default();
            Ok(RunRow {
                summary: run_summary(r)?,
                log,
                log_nodes,
                critical_path: serde_json::from_str(&cp).unwrap_or_default(),
                git_commit: r.get(11)?,
            })
        },
    )
    .optional()
}

pub fn node_results(c: &Connection, run_id: RunId) -> rusqlite::Result<Vec<NodeResult>> {
    let mut st = c.prepare(
        "SELECT unique_id, name, resource_type, status, thread, started_at, completed_at,
            execution_time, message, failures
         FROM node_results WHERE run_id = ?1 ORDER BY started_at, unique_id",
    )?;
    let rows = st
        .query_map([run_id], |r| {
            Ok(NodeResult {
                unique_id: r.get(0)?,
                name: r.get(1)?,
                resource_type: r.get(2)?,
                status: r.get(3)?,
                thread: r.get(4)?,
                started_at: r.get(5)?,
                completed_at: r.get(6)?,
                execution_time: r.get(7)?,
                message: r.get(8)?,
                failures: r.get(9)?,
            })
        })?
        .collect();
    rows
}

pub fn has_invocation(
    c: &Connection,
    project_id: ProjectId,
    invocation_id: &str,
) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM runs WHERE project_id = ?1 AND invocation_id = ?2)",
        params![project_id, invocation_id],
        |r| r.get(0),
    )
}

/// The newest result per node for a project, from local runs only: imported runs describe
/// another environment and never set a node's status here.
pub fn latest_statuses(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<HashMap<String, LatestStatus>> {
    let mut st = c.prepare(
        "SELECT n.unique_id, n.status, n.execution_time, n.completed_at, n.run_id, n.message,
            n.failures
         FROM node_results n
         JOIN (SELECT nr.unique_id, MAX(nr.run_id) AS run_id
               FROM node_results nr JOIN runs r ON r.id = nr.run_id
               WHERE nr.project_id = ?1 AND r.source = 'local' GROUP BY nr.unique_id) m
           ON m.unique_id = n.unique_id AND m.run_id = n.run_id
         WHERE n.project_id = ?1",
    )?;
    let rows = st.query_map([project_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            LatestStatus {
                status: NodeStatus {
                    status: r.get(1)?,
                    execution_time: r.get(2)?,
                    completed_at: r.get(3)?,
                    run_id: r.get(4)?,
                    message: r.get(5)?,
                    failures: r.get(6)?,
                },
            },
        ))
    })?;
    rows.collect()
}

pub fn node_history(
    c: &Connection,
    project_id: ProjectId,
    unique_id: &str,
) -> rusqlite::Result<Vec<NodeHistoryEntry>> {
    let mut st = c.prepare(
        "SELECT n.run_id, r.command, n.status, n.execution_time, n.completed_at, r.source, r.started_at
         FROM node_results n JOIN runs r ON r.id = n.run_id
         WHERE n.project_id = ?1 AND n.unique_id = ?2
         ORDER BY julianday(COALESCE(n.completed_at, r.started_at)) DESC, n.run_id DESC",
    )?;
    let rows = st
        .query_map(params![project_id, unique_id], |r| {
            Ok(NodeHistoryEntry {
                run_id: r.get(0)?,
                command: r.get(1)?,
                status: r.get(2)?,
                execution_time: r.get(3)?,
                completed_at: r.get(4)?,
                source: r.get(5)?,
                run_started_at: r.get(6)?,
            })
        })?
        .collect();
    rows
}

/// Nodes with a successful local result (`success` or `pass`), with the newest such
/// `completed_at`. Backs the Changes `notBuilt` flag (absent = never built) and the Drift
/// staleness rule (built after the catalog). Imported runs never count (ruling 4).
pub fn successful_nodes(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<HashMap<String, Option<String>>> {
    let mut st = c.prepare(
        "SELECT n.unique_id, MAX(n.completed_at)
         FROM node_results n JOIN runs r ON r.id = n.run_id
         WHERE n.project_id = ?1 AND r.source = 'local' AND n.status IN ('success', 'pass')
         GROUP BY n.unique_id",
    )?;
    let rows = st.query_map([project_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

/// A run imported from an artifact location (plan Task 8). `source` is the location name and
/// `external_id` dbt's invocation_id.
pub struct ExternalRun<'a> {
    pub project_id: ProjectId,
    pub source: &'a str,
    pub external_id: &'a str,
    pub invocation_failed: bool,
    pub command: &'a str,
    pub target: Option<&'a str>,
    pub status: &'a str,
    pub started_at: Option<&'a str>,
    pub finished_at: Option<&'a str>,
    pub counts: &'a BTreeMap<String, u32>,
    pub total: Option<u32>,
    pub git_commit: Option<&'a str>,
    pub git_branch: Option<&'a str>,
    pub critical_path: &'a [String],
}

/// True when this location already imported this invocation.
pub fn has_external_run(
    c: &Connection,
    project_id: ProjectId,
    source: &str,
    external_id: &str,
) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM runs
           WHERE project_id = ?1 AND source = ?2 AND external_id = ?3)",
        params![project_id, source, external_id],
        |r| r.get(0),
    )
}

/// Stores an imported run and its node results in one transaction. False (and nothing written)
/// when this `(source, external_id)` is already stored.
pub fn insert_external_run(
    c: &mut Connection,
    r: &ExternalRun,
    results: &[NodeResult],
) -> rusqlite::Result<bool> {
    let tx = c.transaction()?;
    let n = tx.execute(
        "INSERT OR IGNORE INTO runs (project_id, command, target, deferred, status, started_at,
            finished_at, counts, total, git_commit, critical_path, source, external_id, git_branch, invocation_failed)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            r.project_id,
            r.command,
            r.target,
            r.status,
            r.started_at,
            r.finished_at,
            serde_json::to_string(r.counts).unwrap_or_default(),
            r.total,
            r.git_commit,
            serde_json::to_string(r.critical_path).unwrap_or_default(),
            r.source,
            r.external_id,
            r.git_branch,
            r.invocation_failed,
        ],
    )?;
    if n == 0 {
        return Ok(false);
    }
    let run_id = tx.last_insert_rowid();
    insert_node_results(&tx, run_id, r.project_id, results)?;
    tx.commit()?;
    Ok(true)
}

/// Replace a single imported result set and its aggregates together. Older databases
/// cannot distinguish an invocation error from a node error, so preserve that error.
pub fn merge_external_results(
    c: &mut Connection,
    project: ProjectId,
    source: &str,
    external: &str,
    incoming: Vec<NodeResult>,
    critical: impl FnOnce(&[NodeResult]) -> Vec<String>,
) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let (id, failed): (RunId, bool) = tx.query_row(
        "SELECT id, COALESCE(invocation_failed, status != 'success') FROM runs
         WHERE project_id=?1 AND source=?2 AND external_id=?3",
        params![project, source, external],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let old = node_results(&tx, id)?;
    let rows = crate::locations::scan::reconcile(old.iter().cloned().chain(incoming).collect());
    if rows == old {
        return Ok(());
    }
    let mut counts = BTreeMap::new();
    for r in &rows {
        *counts.entry(&r.status).or_insert(0u32) += 1;
    }
    let status = if failed
        || rows
            .iter()
            .any(|r| matches!(r.status.as_str(), "error" | "fail" | "runtime error"))
    {
        "error"
    } else {
        "success"
    };
    let costs = node_costs(&tx, id)?;
    tx.execute("DELETE FROM node_results WHERE run_id=?1", [id])?;
    insert_node_results(&tx, id, project, &rows)?;
    set_node_costs(&tx, id, &costs)?;
    tx.execute(
        "UPDATE runs SET status=?2, counts=?3, total=?4, critical_path=?5 WHERE id=?1",
        params![
            id,
            status,
            serde_json::to_string(&counts).unwrap(),
            rows.len(),
            serde_json::to_string(&critical(&rows)).unwrap()
        ],
    )?;
    tx.commit()
}

// ---- run logs, query cost, freshness history, insights (Wave 6) ----

/// Runs per project whose parsed log is kept (ruling 26).
pub const LOG_RUNS_KEEP: i64 = 50;

/// Stores a run's parsed log, the newest [`LOG_CAP`] lines, replacing any it had. Then drops
/// the parsed logs of the project's runs older than its newest [`LOG_RUNS_KEEP`] (ruling 26);
/// their raw `runs.log` stays.
pub fn insert_log_lines(
    c: &Connection,
    run_id: RunId,
    project_id: ProjectId,
    lines: &[LogLine],
) -> rusqlite::Result<()> {
    c.execute("DELETE FROM log_lines WHERE run_id = ?1", [run_id])?;
    let start = lines.len().saturating_sub(LOG_CAP);
    let mut st = c.prepare(
        "INSERT INTO log_lines (run_id, project_id, seq, ts, level, code, event, unique_id, message)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for (i, l) in lines[start..].iter().enumerate() {
        st.execute(params![
            run_id,
            project_id,
            i as i64,
            l.ts,
            l.level,
            l.code,
            l.event,
            l.unique_id,
            l.message
        ])?;
    }
    c.execute(
        "DELETE FROM log_lines WHERE project_id = ?1 AND run_id NOT IN (
           SELECT id FROM runs WHERE project_id = ?1
           ORDER BY COALESCE(started_at, '') DESC, id DESC LIMIT ?2)",
        params![project_id, LOG_RUNS_KEEP],
    )?;
    Ok(())
}

pub fn has_log_lines(c: &Connection, run_id: RunId) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM log_lines WHERE run_id = ?1)",
        [run_id],
        |r| r.get(0),
    )
}

pub fn log_lines(c: &Connection, run_id: RunId) -> rusqlite::Result<Vec<LogLine>> {
    let mut st = c.prepare(
        "SELECT ts, level, code, event, unique_id, message FROM log_lines
         WHERE run_id = ?1 ORDER BY seq",
    )?;
    let rows = st
        .query_map([run_id], |r| {
            Ok(LogLine {
                ts: r.get(0)?,
                level: r.get(1)?,
                code: r.get(2)?,
                event: r.get(3)?,
                unique_id: r.get(4)?,
                message: r.get(5)?,
            })
        })?
        .collect();
    rows
}

/// Sets query id, rows and bytes on a run's results; a value already stored stays when the new
/// one is unknown.
pub fn set_node_costs(
    c: &Connection,
    run_id: RunId,
    costs: &BTreeMap<String, NodeCost>,
) -> rusqlite::Result<()> {
    let mut st = c.prepare(
        "UPDATE node_results SET query_id = COALESCE(?3, query_id),
            rows_affected = COALESCE(?4, rows_affected), bytes = COALESCE(?5, bytes)
         WHERE run_id = ?1 AND unique_id = ?2",
    )?;
    for (uid, k) in costs {
        st.execute(params![run_id, uid, k.query_id, k.rows_affected, k.bytes])?;
    }
    Ok(())
}

pub fn node_costs(c: &Connection, run_id: RunId) -> rusqlite::Result<BTreeMap<String, NodeCost>> {
    let mut st = c.prepare(
        "SELECT unique_id, query_id, rows_affected, bytes FROM node_results
         WHERE run_id = ?1 AND (query_id IS NOT NULL OR rows_affected IS NOT NULL
           OR bytes IS NOT NULL)",
    )?;
    let rows = st.query_map([run_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            NodeCost {
                query_id: r.get(1)?,
                rows_affected: r.get(2)?,
                bytes: r.get(3)?,
            },
        ))
    })?;
    rows.collect()
}

/// The run of a dbt invocation: an imported run of this source first, else any run of the
/// project with that invocation.
pub fn run_for_invocation(
    c: &Connection,
    project_id: ProjectId,
    invocation_id: &str,
    source: &str,
) -> rusqlite::Result<Option<RunId>> {
    c.query_row(
        "SELECT id FROM runs WHERE project_id = ?1 AND (external_id = ?2 OR invocation_id = ?2)
         ORDER BY (source = ?3) DESC, id DESC LIMIT 1",
        params![project_id, invocation_id, source],
        |r| r.get(0),
    )
    .optional()
}

/// Stores one freshness check (`checked_at`) of a source ("local" or a location name); a check
/// stored before is left alone. Keeps the newest [`FRESHNESS_KEEP`] per table and source.
pub fn insert_freshness(
    c: &Connection,
    project_id: ProjectId,
    source: &str,
    checked_at: &str,
    rows: &[FreshnessRow],
) -> rusqlite::Result<()> {
    let mut st = c.prepare(
        "INSERT OR IGNORE INTO freshness_results (project_id, source, unique_id, name, checked_at,
            status, max_loaded_at, age_secs, warn_after, error_after)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for r in rows {
        st.execute(params![
            project_id,
            source,
            r.unique_id,
            r.name,
            checked_at,
            r.status,
            r.max_loaded_at,
            r.age_secs,
            r.warn_after,
            r.error_after
        ])?;
    }
    c.execute(
        "DELETE FROM freshness_results WHERE project_id = ?1 AND source = ?2 AND rowid NOT IN
           (SELECT rowid FROM (SELECT rowid, ROW_NUMBER() OVER
              (PARTITION BY unique_id ORDER BY checked_at DESC) AS n
            FROM freshness_results WHERE project_id = ?1 AND source = ?2) WHERE n <= ?3)",
        params![project_id, source, FRESHNESS_KEEP],
    )?;
    Ok(())
}

/// Every stored freshness check of a project as series per source and table, oldest point
/// first; limits from the newest check.
pub fn freshness_history(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<Vec<FreshnessSeries>> {
    let mut st = c.prepare(
        "SELECT source, unique_id, name, checked_at, status, max_loaded_at, age_secs, warn_after,
            error_after
         FROM freshness_results WHERE project_id = ?1
         ORDER BY source, unique_id, checked_at",
    )?;
    let mut out: Vec<FreshnessSeries> = Vec::new();
    let rows = st.query_map([project_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            FreshnessPoint {
                checked_at: r.get(3)?,
                status: r.get(4)?,
                max_loaded_at: r.get(5)?,
                age_secs: r.get(6)?,
            },
            r.get::<_, Option<f64>>(7)?,
            r.get::<_, Option<f64>>(8)?,
        ))
    })?;
    for row in rows {
        let (source, unique_id, name, point, warn_after, error_after) = row?;
        match out.last_mut() {
            Some(s) if s.source == source && s.unique_id == unique_id => {
                s.name = name;
                s.warn_after = warn_after;
                s.error_after = error_after;
                s.points.push(point);
            }
            _ => out.push(FreshnessSeries {
                source,
                unique_id,
                name,
                warn_after,
                error_after,
                points: vec![point],
            }),
        }
    }
    Ok(out)
}

/// Sources with stored node results, "local" first.
pub fn result_sources(c: &Connection, project_id: ProjectId) -> rusqlite::Result<Vec<String>> {
    let mut st = c.prepare(
        "SELECT DISTINCT r.source FROM runs r
         WHERE r.project_id = ?1 AND EXISTS (SELECT 1 FROM node_results n WHERE n.run_id = r.id)
         ORDER BY r.source != 'local', r.source",
    )?;
    let rows = st.query_map([project_id], |r| r.get(0))?.collect();
    rows
}

/// A source's results since `since` (RFC 3339), for Insights.
pub fn result_points(
    c: &Connection,
    project_id: ProjectId,
    source: &str,
    since: &str,
) -> rusqlite::Result<Vec<crate::insights::ResultPoint>> {
    let mut st = c.prepare(
        "SELECT n.unique_id, n.name, n.resource_type, n.status, n.execution_time,
            COALESCE(n.completed_at, r.started_at) AS at, n.run_id, n.query_id, n.rows_affected,
            n.bytes
         FROM node_results n JOIN runs r ON r.id = n.run_id
         WHERE n.project_id = ?1 AND r.source = ?2 AND at >= ?3",
    )?;
    let rows = st
        .query_map(params![project_id, source, since], |r| {
            Ok(crate::insights::ResultPoint {
                unique_id: r.get(0)?,
                name: r.get(1)?,
                resource_type: r.get(2)?,
                status: r.get(3)?,
                execution_time: r.get(4)?,
                at: r.get(5)?,
                run_id: r.get(6)?,
                cost: NodeCost {
                    query_id: r.get(7)?,
                    rows_affected: r.get(8)?,
                    bytes: r.get(9)?,
                },
            })
        })?
        .collect();
    rows
}

/// Warn and error log lines of runs since `since` (RFC 3339), every source, for Diagnostics.
pub fn diag_lines(
    c: &Connection,
    project_id: ProjectId,
    since: &str,
) -> rusqlite::Result<Vec<crate::insights::DiagLine>> {
    let mut st = c.prepare(
        "SELECT l.ts, l.level, l.code, l.event, l.unique_id, l.message, l.run_id, r.source,
            COALESCE(l.ts, r.started_at) AS at
         FROM log_lines l JOIN runs r ON r.id = l.run_id
         WHERE l.project_id = ?1 AND l.level IN ('warn', 'error') AND at >= ?2",
    )?;
    let rows = st
        .query_map(params![project_id, since], |r| {
            Ok(crate::insights::DiagLine {
                line: LogLine {
                    ts: r.get(0)?,
                    level: r.get(1)?,
                    code: r.get(2)?,
                    event: r.get(3)?,
                    unique_id: r.get(4)?,
                    message: r.get(5)?,
                },
                run_id: r.get(6)?,
                source: r.get(7)?,
                at: r.get(8)?,
            })
        })?
        .collect();
    rows
}

/// The run to compare a run with by default (ruling 25): the newest prod run sharing at least
/// half of this run's nodes; with none, the newest run of another source that does; otherwise
/// none. Carries the overlap so the picker can say why it was chosen.
pub fn compare_default(c: &Connection, run_id: RunId) -> rusqlite::Result<Option<CompareDefault>> {
    let Some((project_id, source)) = c
        .query_row(
            "SELECT project_id, source FROM runs WHERE id = ?1",
            [run_id],
            |r| Ok((r.get::<_, ProjectId>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let own: i64 = c.query_row(
        "SELECT COUNT(*) FROM node_results WHERE run_id = ?1",
        [run_id],
        |r| r.get(0),
    )?;
    if own == 0 {
        return Ok(None);
    }
    let mut st = c.prepare(
        "SELECT r.id, r.source, COALESCE(r.started_at, '9999') AS s, COUNT(*) AS overlap
         FROM runs r JOIN node_results n ON n.run_id = r.id
         WHERE r.project_id = ?1 AND r.id != ?2
           AND n.unique_id IN (SELECT unique_id FROM node_results WHERE run_id = ?2)
         GROUP BY r.id ORDER BY s DESC, r.id DESC",
    )?;
    let cands: Vec<(RunId, String, String, i64)> = st
        .query_map(params![project_id, run_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let enough = |n: i64| n * 2 >= own;
    let pick = cands
        .iter()
        .find(|(_, s, _, n)| s == PROD && enough(*n))
        .or_else(|| cands.iter().find(|(_, s, _, n)| *s != source && enough(*n)));
    Ok(pick.map(|(id, s, _, n)| CompareDefault {
        run_id: *id,
        source: s.clone(),
        shared: *n as u32,
        total: own as u32,
    }))
}

/// The location name Insights, Health and Compare prefer (rulings 12 and 25).
pub const PROD: &str = "prod";

// ---- Changes base ----

/// The stored Changes base kind ("uncommitted" | "branch" | "production" | "myDev");
/// None = default.
pub fn get_change_base(c: &Connection, project_id: ProjectId) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT change_base FROM projects WHERE id = ?1",
        [project_id],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
}

pub fn set_change_base(
    c: &Connection,
    project_id: ProjectId,
    kind: Option<&str>,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE projects SET change_base = ?2 WHERE id = ?1",
        params![project_id, kind],
    )?;
    Ok(())
}

/// The project's My dev snapshot (spec D9): when it was taken and from which run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyDevSnapshot {
    pub taken_at: String,
    pub run_id: RunId,
}

pub fn my_dev_snapshot(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<Option<MyDevSnapshot>> {
    c.query_row(
        "SELECT taken_at, run_id FROM my_dev_snapshots WHERE project_id = ?1",
        [project_id],
        |r| {
            Ok(MyDevSnapshot {
                taken_at: r.get(0)?,
                run_id: r.get(1)?,
            })
        },
    )
    .optional()
}

/// A stored run's command, None when the run is gone.
pub fn run_command(c: &Connection, run_id: RunId) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT command FROM runs WHERE id = ?1", [run_id], |r| {
        r.get(0)
    })
    .optional()
}

/// Records a new snapshot, replacing the previous one.
pub fn set_my_dev_snapshot(
    c: &Connection,
    project_id: ProjectId,
    snap: &MyDevSnapshot,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO my_dev_snapshots (project_id, taken_at, run_id) VALUES (?1, ?2, ?3)
         ON CONFLICT(project_id) DO UPDATE SET taken_at = excluded.taken_at,
           run_id = excluded.run_id",
        params![project_id, snap.taken_at, snap.run_id],
    )?;
    Ok(())
}

// ---- Compare with prod ----

/// One stored compare (`data_diffs`). `payload_json` is a types::DiffResult.
#[derive(Debug, Clone, PartialEq)]
pub struct DataDiffRow {
    pub unique_id: String,
    pub dev_run_id: Option<RunId>,
    pub prod_generated_at: Option<String>,
    pub ran_at: String,
    pub sample_pct: Option<u32>,
    pub payload_json: String,
}

/// Stores a compare, replacing the node's previous one (D7 keeps the latest per node).
pub fn put_data_diff(c: &Connection, project_id: ProjectId, d: &DataDiffRow) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO data_diffs (project_id, unique_id, dev_run_id, prod_generated_at, ran_at,
           sample_pct, payload_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(project_id, unique_id) DO UPDATE SET dev_run_id = excluded.dev_run_id,
           prod_generated_at = excluded.prod_generated_at, ran_at = excluded.ran_at,
           sample_pct = excluded.sample_pct, payload_json = excluded.payload_json",
        params![
            project_id,
            d.unique_id,
            d.dev_run_id,
            d.prod_generated_at,
            d.ran_at,
            d.sample_pct,
            d.payload_json
        ],
    )?;
    Ok(())
}

pub fn data_diffs(c: &Connection, project_id: ProjectId) -> rusqlite::Result<Vec<DataDiffRow>> {
    let mut st = c.prepare(
        "SELECT unique_id, dev_run_id, prod_generated_at, ran_at, sample_pct, payload_json
         FROM data_diffs WHERE project_id = ?1 ORDER BY unique_id",
    )?;
    let rows = st.query_map([project_id], |r| {
        Ok(DataDiffRow {
            unique_id: r.get(0)?,
            dev_run_id: r.get(1)?,
            prod_generated_at: r.get(2)?,
            ran_at: r.get(3)?,
            sample_pct: r.get(4)?,
            payload_json: r.get(5)?,
        })
    })?;
    rows.collect()
}

/// A node's successful local results from runs that may have built it, with their run's
/// command, target and start, newest first: what the Compare guards read (D3). Imported runs
/// never count. The words build, run, snapshot or retry must appear in the command, so compiles,
/// shows and docs runs can't push the builds out of `limit`; `guard::last_build` still checks
/// the verb exactly.
pub fn node_builds(
    c: &Connection,
    project_id: ProjectId,
    unique_id: &str,
    limit: u32,
) -> rusqlite::Result<Vec<crate::diff::guard::Build>> {
    let mut st = c.prepare(
        "SELECT n.run_id, n.completed_at, r.command, r.target, r.started_at
         FROM node_results n JOIN runs r ON r.id = n.run_id
         WHERE n.project_id = ?1 AND n.unique_id = ?2 AND r.source = 'local'
           AND n.status = 'success'
           AND (' ' || r.command || ' ' LIKE '% build %' OR ' ' || r.command || ' ' LIKE '% run %'
             OR ' ' || r.command || ' ' LIKE '% snapshot %'
             OR ' ' || r.command || ' ' LIKE '% retry %')
         ORDER BY n.run_id DESC LIMIT ?3",
    )?;
    let rows = st.query_map(params![project_id, unique_id, limit], |r| {
        Ok(crate::diff::guard::Build {
            run_id: r.get(0)?,
            completed_at: r.get(1)?,
            command: r.get(2)?,
            target: r.get(3)?,
            started_at: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// The columns the user ignores per node of a project (ruling 27).
pub fn diff_ignored(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<HashMap<String, Vec<String>>> {
    let mut st = c.prepare(
        "SELECT unique_id, column_name FROM diff_ignored_columns WHERE project_id = ?1
         ORDER BY unique_id, column_name",
    )?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let rows = st.query_map([project_id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
    for row in rows {
        let (uid, col) = row?;
        out.entry(uid).or_default().push(col);
    }
    Ok(out)
}

/// Replaces the columns ignored for a node.
pub fn set_diff_ignored(
    c: &Connection,
    project_id: ProjectId,
    unique_id: &str,
    columns: &[String],
) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM diff_ignored_columns WHERE project_id = ?1 AND unique_id = ?2",
        params![project_id, unique_id],
    )?;
    for col in columns {
        tx.execute(
            "INSERT OR IGNORE INTO diff_ignored_columns (project_id, unique_id, column_name)
             VALUES (?1, ?2, ?3)",
            params![project_id, unique_id, col],
        )?;
    }
    tx.commit()
}

// ---- Health ----

/// One stored Health result. `payload_json` is the kind's payload type from types.rs.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthRow {
    pub kind: String,
    pub ran_at: String,
    pub status: String,
    pub payload_json: String,
}

/// Stores the latest result of a check, replacing the previous one of the same kind.
pub fn upsert_health(c: &Connection, project_id: ProjectId, h: &HealthRow) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO health_checks (project_id, kind, ran_at, status, payload_json)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(project_id, kind) DO UPDATE SET
           ran_at = excluded.ran_at, status = excluded.status,
           payload_json = excluded.payload_json",
        params![project_id, h.kind, h.ran_at, h.status, h.payload_json],
    )?;
    Ok(())
}

/// Every stored result for a project, one per kind, ordered by kind.
pub fn get_health(c: &Connection, project_id: ProjectId) -> rusqlite::Result<Vec<HealthRow>> {
    let mut st = c.prepare(
        "SELECT kind, ran_at, status, payload_json FROM health_checks
         WHERE project_id = ?1 ORDER BY kind",
    )?;
    let rows = st
        .query_map([project_id], |r| {
            Ok(HealthRow {
                kind: r.get(0)?,
                ran_at: r.get(1)?,
                status: r.get(2)?,
                payload_json: r.get(3)?,
            })
        })?
        .collect();
    rows
}

// ---- artifact locations ----

#[derive(Debug, Clone, PartialEq)]
pub struct LocationRow {
    pub name: String,
    pub path: String,
    pub last_scan_at: Option<String>,
    pub last_success_at: Option<String>,
    /// A serialized `ScanReport`.
    pub last_scan_json: Option<String>,
}

pub fn list_locations(c: &Connection, project_id: ProjectId) -> rusqlite::Result<Vec<LocationRow>> {
    let mut st = c.prepare(
        "SELECT name, path, last_scan_at, last_scan_json, last_success_at FROM artifact_locations
         WHERE project_id = ?1 ORDER BY name",
    )?;
    let rows = st
        .query_map([project_id], |r| {
            Ok(LocationRow {
                name: r.get(0)?,
                path: r.get(1)?,
                last_scan_at: r.get(2)?,
                last_scan_json: r.get(3)?,
                last_success_at: r.get(4)?,
            })
        })?
        .collect();
    rows
}

/// False when the project already has a location with this name.
pub fn add_location(
    c: &Connection,
    project_id: ProjectId,
    name: &str,
    path: &str,
) -> rusqlite::Result<bool> {
    let n = c.execute(
        "INSERT OR IGNORE INTO artifact_locations (project_id, name, path) VALUES (?1, ?2, ?3)",
        params![project_id, name, path],
    )?;
    Ok(n > 0)
}

/// The project's environment variable overrides, by name.
pub fn env_overrides(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st =
        c.prepare("SELECT name, value FROM env_overrides WHERE project_id = ?1 ORDER BY name")?;
    let rows = st
        .query_map([project_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect();
    rows
}

/// Sets an override, or removes it with `None`.
pub fn set_env_override(
    c: &Connection,
    project_id: ProjectId,
    name: &str,
    value: Option<&str>,
) -> rusqlite::Result<()> {
    match value {
        Some(v) => c.execute(
            "INSERT INTO env_overrides (project_id, name, value) VALUES (?1, ?2, ?3)
             ON CONFLICT(project_id, name) DO UPDATE SET value = excluded.value",
            params![project_id, name, v],
        )?,
        None => c.execute(
            "DELETE FROM env_overrides WHERE project_id = ?1 AND name = ?2",
            params![project_id, name],
        )?,
    };
    Ok(())
}

/// Removes the location only; runs already imported from it stay in history.
pub fn remove_location(c: &Connection, project_id: ProjectId, name: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM artifact_locations WHERE project_id = ?1 AND name = ?2",
        params![project_id, name],
    )?;
    Ok(())
}

pub fn set_location_scan(
    c: &Connection,
    project_id: ProjectId,
    name: &str,
    at: &str,
    scan_json: &str,
    complete: bool,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE artifact_locations SET last_scan_at = ?3, last_scan_json = ?4,
            last_success_at = CASE WHEN ?5 THEN ?3 ELSE last_success_at END
         WHERE project_id = ?1 AND name = ?2",
        params![project_id, name, at, scan_json, complete],
    )?;
    Ok(())
}

/// True when this file was already read with exactly this size and mtime (unix seconds).
pub fn seen_file(
    c: &Connection,
    project_id: ProjectId,
    path: &str,
    size: i64,
    mtime: i64,
) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM location_files
           WHERE project_id = ?1 AND path = ?2 AND size = ?3 AND mtime = ?4)",
        params![project_id, path, size, mtime],
        |r| r.get(0),
    )
}

/// Remembers a file as read. Only call for files that were read successfully and fully used.
pub fn mark_file(
    c: &Connection,
    project_id: ProjectId,
    path: &str,
    size: i64,
    mtime: i64,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO location_files (project_id, path, size, mtime)
         VALUES (?1, ?2, ?3, ?4)",
        params![project_id, path, size, mtime],
    )?;
    Ok(())
}

// ---- queries ----

/// Records a console query that ran, with its duration and row count (None when it failed);
/// `truncated` when the rows filled the limit, so there may be more. A repeat of the newest
/// query updates that row instead of adding one. Keeps the newest 100.
pub fn add_query(
    c: &Connection,
    project_id: ProjectId,
    sql: &str,
    elapsed_ms: Option<u64>,
    rows: Option<u64>,
    truncated: bool,
) -> rusqlite::Result<()> {
    let newest: Option<(i64, String)> = c
        .query_row(
            "SELECT id, sql FROM queries WHERE project_id = ?1 ORDER BY id DESC LIMIT 1",
            [project_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (elapsed, rows) = (elapsed_ms.map(|v| v as i64), rows.map(|v| v as i64));
    match newest {
        Some((id, newest)) if newest == sql => {
            c.execute(
                "UPDATE queries SET created_at = ?2, elapsed_ms = ?3, row_count = ?4,
                   truncated = ?5 WHERE id = ?1",
                params![id, crate::util::now(), elapsed, rows, truncated],
            )?;
        }
        _ => {
            c.execute(
                "INSERT INTO queries (project_id, sql, created_at, elapsed_ms, row_count, truncated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![project_id, sql, crate::util::now(), elapsed, rows, truncated],
            )?;
        }
    }
    c.execute(
        "DELETE FROM queries WHERE project_id = ?1 AND id NOT IN
           (SELECT id FROM queries WHERE project_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![project_id, QUERY_HISTORY_CAP],
    )?;
    Ok(())
}

/// Keeps a query that never ran (no duration, no rows), unless the history already has it.
pub fn save_draft(c: &Connection, project_id: ProjectId, sql: &str) -> rusqlite::Result<()> {
    let known: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM queries WHERE project_id = ?1 AND sql = ?2)",
        params![project_id, sql],
        |r| r.get(0),
    )?;
    if known {
        return Ok(());
    }
    add_query(c, project_id, sql, None, None, false)
}

pub fn query_history(
    c: &Connection,
    project_id: ProjectId,
) -> rusqlite::Result<Vec<QueryHistoryEntry>> {
    let mut st = c.prepare(
        "SELECT sql, created_at, elapsed_ms, row_count, truncated FROM queries
         WHERE project_id = ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = st
        .query_map(params![project_id, QUERY_HISTORY_CAP], |r| {
            Ok(QueryHistoryEntry {
                sql: r.get(0)?,
                ran_at: r.get(1)?,
                elapsed_ms: r.get::<_, Option<i64>>(2)?.map(|v| v as u64),
                rows: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                truncated: r.get::<_, i64>(4)? != 0,
            })
        })?
        .collect();
    rows
}

// ---- dbt version cache ----

pub fn cached_version(c: &Connection, path: &str, mtime: i64) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT output FROM dbt_versions WHERE path = ?1 AND mtime = ?2",
        params![path, mtime],
        |r| r.get(0),
    )
    .optional()
}

pub fn put_version(c: &Connection, path: &str, mtime: i64, output: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO dbt_versions (path, mtime, output) VALUES (?1, ?2, ?3)",
        params![path, mtime, output],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        migrate(&c).unwrap();
        c
    }

    fn version(c: &Connection) -> i64 {
        c.query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    }

    fn result(uid: &str, status: &str) -> NodeResult {
        NodeResult {
            unique_id: uid.into(),
            name: name_of(uid),
            resource_type: "model".into(),
            status: status.into(),
            thread: None,
            started_at: None,
            completed_at: Some("2026-12-10T10:00:00.000Z".into()),
            execution_time: Some(1.0),
            message: None,
            failures: None,
        }
    }

    fn name_of(uid: &str) -> String {
        uid.rsplit('.').next().unwrap().into()
    }

    fn local_run(c: &mut Connection, p: ProjectId, started: &str, results: &[NodeResult]) -> RunId {
        let id = insert_run(
            c,
            &NewRun {
                project_id: p,
                command: "build",
                target: None,
                deferred: false,
                status: "running",
                started_at: Some(started),
            },
        )
        .unwrap();
        let f = FinishedRun {
            status: "success".into(),
            started_at: None,
            finished_at: started.into(),
            counts: BTreeMap::new(),
            total: None,
            exit_code: Some(0),
            git_commit: Some("abc".into()),
            critical_path: vec![],
            log: vec![],
            log_nodes: vec![],
            invocation_id: None,
        };
        finish_run(c, id, p, &f, results).unwrap();
        id
    }

    fn external<'a>(
        p: ProjectId,
        ext: &'a str,
        counts: &'a BTreeMap<String, u32>,
    ) -> ExternalRun<'a> {
        ExternalRun {
            project_id: p,
            source: "prod",
            external_id: ext,
            invocation_failed: true,
            command: "build -s tag:daily",
            target: Some("prod"),
            status: "error",
            started_at: Some("2026-12-11T06:00:00.000Z"),
            finished_at: Some("2026-12-11T06:10:00.000Z"),
            counts,
            total: Some(1),
            git_commit: Some("def"),
            git_branch: Some("main"),
            critical_path: &[],
        }
    }

    #[test]
    fn migrating_a_v0_database_keeps_its_rows() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        assert_eq!(version(&c), 0);
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        set_defer(&c, p, Some("/prod"), true).unwrap();
        // v0 rows written as v0 had them (node_results has no later columns yet).
        c.execute_batch(&format!(
            "INSERT INTO runs (id, project_id, command, status, started_at)
               VALUES (1, {p}, 'build', 'success', '2026-12-10T10:00:00.000Z');
             INSERT INTO node_results (run_id, project_id, unique_id, name, resource_type, status)
               VALUES (1, {p}, 'model.x.a', 'a', 'model', 'success');
             INSERT INTO queries (project_id, sql, created_at)
               VALUES ({p}, 'select 1', '2026-12-10T10:00:00.000Z');"
        ))
        .unwrap();

        migrate(&c).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as i64);
        let row = get_project(&c, p).unwrap().unwrap();
        assert_eq!(row.defer_path.as_deref(), Some("/prod"));
        assert!(row.defer_enabled);
        assert_eq!(get_change_base(&c, p).unwrap(), None);
        let runs = list_runs(&c, p, 10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].source, LOCAL);
        assert_eq!(runs[0].git_sha, None); // local runs keep their commit in RunDetail
        assert_eq!(node_results(&c, runs[0].id).unwrap().len(), 1);
        assert_eq!(node_results(&c, runs[0].id).unwrap()[0].failures, None);
        let h = query_history(&c, p).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].sql, "select 1");
        assert_eq!((h[0].elapsed_ms, h[0].rows), (None, None));

        // the real write path works on the migrated database, new columns included
        let mut c = c;
        let mut t = result("test.x.unique_a_id", "fail");
        t.failures = Some(4);
        let id = local_run(&mut c, p, "2026-12-11T10:00:00.000Z", &[t]);
        assert_eq!(node_results(&c, id).unwrap()[0].failures, Some(4));
        assert_eq!(
            latest_statuses(&c, p).unwrap()["test.x.unique_a_id"]
                .status
                .failures,
            Some(4)
        );
    }

    #[test]
    fn populated_v4_database_upgrades_through_migration_5() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        for (i, m) in MIGRATIONS[..4].iter().enumerate() {
            c.execute_batch(m).unwrap();
            c.pragma_update(None, "user_version", (i + 1) as i64)
                .unwrap();
        }
        c.execute_batch(
            "INSERT INTO projects (id, path, name, added_at) VALUES (1, '/p', 'p', '2026-12-01');
             INSERT INTO runs (id, project_id, command, status, started_at, log, source)
               VALUES (7, 1, 'build', 'success', '2026-12-10T10:00:00Z', 'old raw log', 'local');
             INSERT INTO node_results (run_id, project_id, unique_id, name, resource_type, status,
               execution_time, failures)
               VALUES (7, 1, 'model.p.a', 'a', 'model', 'success', 1.5, NULL);",
        )
        .unwrap();
        assert_eq!(version(&c), 4);
        migrate(&c).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as i64);

        // old rows read back, new cost columns empty, then writable
        let r = node_results(&c, 7).unwrap();
        assert_eq!((r.len(), r[0].unique_id.as_str()), (1, "model.p.a"));
        assert!(node_costs(&c, 7).unwrap().is_empty());
        let mut costs = BTreeMap::new();
        costs.insert(
            "model.p.a".to_string(),
            NodeCost {
                query_id: Some("q".into()),
                rows_affected: Some(4),
                bytes: None,
            },
        );
        set_node_costs(&c, 7, &costs).unwrap();
        assert_eq!(node_costs(&c, 7).unwrap(), costs);

        // the old run has no parsed log until one is stored; its raw log stays
        assert!(!has_log_lines(&c, 7).unwrap());
        insert_log_lines(&c, 7, 1, &[line("warn", "1097", None, "unused")]).unwrap();
        assert_eq!(log_lines(&c, 7).unwrap().len(), 1);
        let raw: String = c
            .query_row("SELECT log FROM runs WHERE id = 7", [], |r| r.get(0))
            .unwrap();
        assert_eq!(raw, "old raw log");

        insert_freshness(
            &c,
            1,
            "prod",
            "2026-12-11T00:00:00Z",
            &[fresh("source.p.s.t", "warn", 3600.0)],
        )
        .unwrap();
        let h = freshness_history(&c, 1).unwrap();
        assert_eq!((h.len(), h[0].points[0].status.as_str()), (1, "warn"));
        // deleting the run cascades to its parsed log
        c.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM runs WHERE id = 7;")
            .unwrap();
        assert!(!has_log_lines(&c, 7).unwrap());
    }

    #[test]
    fn populated_v5_database_upgrades_through_migration_6() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        for (i, m) in MIGRATIONS[..5].iter().enumerate() {
            c.execute_batch(m).unwrap();
            c.pragma_update(None, "user_version", (i + 1) as i64)
                .unwrap();
        }
        c.execute_batch(
            "INSERT INTO projects (id, path, name, added_at, change_base)
               VALUES (1, '/p', 'p', '2026-12-01', 'production');
             INSERT INTO projects (id, path, name, added_at) VALUES (2, '/q', 'q', '2026-12-01');
             INSERT INTO runs (id, project_id, command, status, started_at, source)
               VALUES (7, 1, 'build', 'success', '2026-12-10T10:00:00Z', 'local');
             INSERT INTO node_results (run_id, project_id, unique_id, name, resource_type, status,
               query_id)
               VALUES (7, 1, 'model.p.a', 'a', 'model', 'success', 'q1');
             INSERT INTO log_lines (run_id, project_id, seq, level, message)
               VALUES (7, 1, 0, 'info', 'hello');",
        )
        .unwrap();
        assert_eq!(version(&c), 5);
        migrate(&c).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as i64);

        // old rows read back untouched
        assert_eq!(
            get_change_base(&c, 1).unwrap().as_deref(),
            Some("production")
        );
        assert_eq!(node_results(&c, 7).unwrap()[0].unique_id, "model.p.a");
        assert_eq!(log_lines(&c, 7).unwrap().len(), 1);
        // no snapshot yet, then one per project, replaced by the next
        assert_eq!(my_dev_snapshot(&c, 1).unwrap(), None);
        let first = MyDevSnapshot {
            taken_at: "2026-12-12T10:00:00Z".into(),
            run_id: 7,
        };
        set_my_dev_snapshot(&c, 1, &first).unwrap();
        assert_eq!(my_dev_snapshot(&c, 1).unwrap(), Some(first));
        let second = MyDevSnapshot {
            taken_at: "2026-12-13T09:00:00Z".into(),
            run_id: 9,
        };
        set_my_dev_snapshot(&c, 1, &second).unwrap();
        assert_eq!(my_dev_snapshot(&c, 1).unwrap(), Some(second));
        // run 9 was never stored (or was deleted): the page shows it without a link
        assert_eq!(run_command(&c, 7).unwrap().as_deref(), Some("build"));
        assert_eq!(run_command(&c, 9).unwrap(), None);
        assert_eq!(my_dev_snapshot(&c, 2).unwrap(), None);
        // the snapshot goes with its project
        c.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM projects WHERE id = 1;")
            .unwrap();
        assert_eq!(my_dev_snapshot(&c, 1).unwrap(), None);
    }

    #[test]
    fn populated_v6_database_upgrades_through_migration_7() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        for (i, m) in MIGRATIONS[..6].iter().enumerate() {
            c.execute_batch(m).unwrap();
            c.pragma_update(None, "user_version", (i + 1) as i64)
                .unwrap();
        }
        c.execute_batch(
            "INSERT INTO projects (id, path, name, added_at) VALUES (1, '/p', 'p', '2026-12-01');
             INSERT INTO my_dev_snapshots (project_id, taken_at, run_id)
               VALUES (1, '2026-12-12T10:00:00Z', 7);
             INSERT INTO runs (id, project_id, command, target, status, started_at, source)
               VALUES (7, 1, 'build -s a', 'dev', 'success', '2026-12-10T10:00:00Z', 'local'),
                      (8, 1, 'compile', 'dev', 'success', '2026-12-10T11:00:00Z', 'local'),
                      (9, 1, 'build', 'prod', 'success', '2026-12-10T12:00:00Z', 'ci'),
                      (10, 1, 'build', 'dev', 'error', '2026-12-10T13:00:00Z', 'local');
             INSERT INTO node_results (run_id, project_id, unique_id, name, resource_type, status,
               completed_at)
               VALUES (7, 1, 'model.p.a', 'a', 'model', 'success', '2026-12-10T10:01:00Z'),
                      (8, 1, 'model.p.a', 'a', 'model', 'success', '2026-12-10T11:01:00Z'),
                      (9, 1, 'model.p.a', 'a', 'model', 'success', '2026-12-10T12:01:00Z'),
                      (10, 1, 'model.p.a', 'a', 'model', 'error', '2026-12-10T13:01:00Z');",
        )
        .unwrap();
        assert_eq!(version(&c), 6);
        migrate(&c).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as i64);
        assert_eq!(my_dev_snapshot(&c, 1).unwrap().unwrap().run_id, 7);
        assert_eq!(c.query_row("SELECT count(*) FROM built_nodes", [], |row| row.get::<_, i64>(0)).unwrap(), 0);

        // successful local results of building verbs only, newest first, with their run's
        // command, target and start: the newer compile can't push the build out of the limit
        let b = node_builds(&c, 1, "model.p.a", 1).unwrap();
        let ids: Vec<(RunId, &str)> = b.iter().map(|b| (b.run_id, b.command.as_str())).collect();
        assert_eq!(ids, vec![(7, "build -s a")]);
        assert_eq!(b[0].target.as_deref(), Some("dev"));
        assert_eq!(b[0].completed_at.as_deref(), Some("2026-12-10T10:01:00Z"));
        assert_eq!(b[0].started_at.as_deref(), Some("2026-12-10T10:00:00Z"));

        // ignored columns per node, replaced as a set
        set_diff_ignored(&c, 1, "model.p.a", &["LOADED_AT".into(), "B".into()]).unwrap();
        set_diff_ignored(&c, 1, "model.p.a", &["LOADED_AT".into()]).unwrap();
        assert_eq!(diff_ignored(&c, 1).unwrap()["model.p.a"], vec!["LOADED_AT".to_string()]);

        // the latest compare per node replaces the previous one
        assert!(data_diffs(&c, 1).unwrap().is_empty());
        let mut d = DataDiffRow {
            unique_id: "model.p.a".into(),
            dev_run_id: Some(7),
            prod_generated_at: Some("2026-12-09T00:00:00Z".into()),
            ran_at: "2026-12-10T14:00:00Z".into(),
            sample_pct: None,
            payload_json: "{}".into(),
        };
        put_data_diff(&c, 1, &d).unwrap();
        d.sample_pct = Some(10);
        d.ran_at = "2026-12-10T15:00:00Z".into();
        put_data_diff(&c, 1, &d).unwrap();
        assert_eq!(data_diffs(&c, 1).unwrap(), vec![d]);
        // and goes with its project
        c.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM projects WHERE id = 1;")
            .unwrap();
        assert!(data_diffs(&c, 1).unwrap().is_empty());
        assert!(diff_ignored(&c, 1).unwrap().is_empty());
    }

    #[test]
    fn source_upgrade_keeps_only_complete_scans() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        for m in &MIGRATIONS[..7] {
            c.execute_batch(m).unwrap();
        }
        c.pragma_update(None, "user_version", 7).unwrap();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        for (name, report) in [("ci", r#"{"skippedFiles":0}"#), ("prod", r#"{"skippedFiles":1}"#)] {
            c.execute("INSERT INTO artifact_locations (project_id,name,path,last_scan_at,last_scan_json)
                VALUES (?1,?2,?2,'before',?3)", params![p, name, report]).unwrap();
        }
        mark_file(&c, p, "results.parquet", 1, 1).unwrap();
        mark_file(&c, p, "dbt.log", 1, 1).unwrap();
        migrate(&c).unwrap();
        assert!(!seen_file(&c, p, "results.parquet", 1, 1).unwrap());
        assert!(seen_file(&c, p, "dbt.log", 1, 1).unwrap());
        set_location_scan(&c, p, "ci", "after", "{}", false).unwrap();
        let rows = list_locations(&c, p).unwrap();
        let ci = rows.iter().find(|r| r.name == "ci").unwrap();
        assert_eq!(ci.last_success_at.as_deref(), Some("before"));
        assert_eq!(ci.last_scan_at.as_deref(), Some("after"));
        assert!(rows.iter().find(|r| r.name == "prod").unwrap().last_success_at.is_none());
    }

    #[test]
    fn migrate_is_idempotent() {
        let c = conn();
        migrate(&c).unwrap();
        migrate(&c).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as i64);
        // Store::open_in_memory runs SCHEMA and migrate on its own connection.
        assert!(Store::open_in_memory().is_ok());
    }

    #[test]
    fn change_base_round_trips() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        set_change_base(&c, p, Some("uncommitted")).unwrap();
        assert_eq!(
            get_change_base(&c, p).unwrap().as_deref(),
            Some("uncommitted")
        );
        set_change_base(&c, p, None).unwrap();
        assert_eq!(get_change_base(&c, p).unwrap(), None);
        assert_eq!(get_change_base(&c, 999).unwrap(), None);
    }

    #[test]
    fn upsert_health_replaces() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let mut h = HealthRow {
            kind: "connection".into(),
            ran_at: "2026-12-11T08:00:00.000Z".into(),
            status: "error".into(),
            payload_json: "{}".into(),
        };
        upsert_health(&c, p, &h).unwrap();
        h.status = "success".into();
        h.ran_at = "2026-12-11T09:00:00.000Z".into();
        upsert_health(&c, p, &h).unwrap();
        let drift = HealthRow {
            kind: "drift".into(),
            ..h.clone()
        };
        upsert_health(&c, p, &drift).unwrap();
        assert_eq!(get_health(&c, p).unwrap(), vec![h, drift]);
    }

    #[test]
    fn external_run_is_stored_once_and_stays_out_of_local_state() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        local_run(
            &mut c,
            p,
            "2026-12-10T10:00:00.000Z",
            &[result("model.x.a", "success")],
        );
        let counts = BTreeMap::from([("error".to_string(), 1)]);
        let res = [result("model.x.a", "error"), result("model.x.b", "success")];
        assert!(insert_external_run(&mut c, &external(p, "inv-1", &counts), &res).unwrap());
        assert!(!insert_external_run(&mut c, &external(p, "inv-1", &counts), &res).unwrap());

        let runs = list_runs(&c, p, 10).unwrap();
        assert_eq!(runs.len(), 2);
        // ordered by start time: the imported run started later
        assert_eq!(runs[0].source, "prod");
        assert_eq!(runs[0].git_sha.as_deref(), Some("def"));
        assert_eq!(runs[0].git_branch.as_deref(), Some("main"));
        assert_eq!(runs[1].source, LOCAL);
        assert_eq!(node_results(&c, runs[0].id).unwrap().len(), 2);

        // imported results never set local status, the run pill or notBuilt
        let latest = latest_statuses(&c, p).unwrap();
        assert_eq!(latest["model.x.a"].status.status, "success");
        assert!(!latest.contains_key("model.x.b"));
        assert_eq!(latest_runs(&c).unwrap()[&p].source, LOCAL);
        assert_eq!(latest_local_run(&c, p).unwrap().unwrap().source, LOCAL);
        let built = successful_nodes(&c, p).unwrap();
        assert!(built.contains_key("model.x.a"));
        assert!(!built.contains_key("model.x.b"));
        let hist = node_history(&c, p, "model.x.a").unwrap();
        assert_eq!(
            hist.iter().map(|h| h.source.as_str()).collect::<Vec<_>>(),
            vec!["prod", LOCAL]
        );
    }

    #[test]
    fn recent_local_builds_do_not_evict_production_timings() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let uid = "model.x.a";
        let counts = BTreeMap::new();
        let mut prod = result(uid, "success");
        prod.completed_at = None;
        prod.execution_time = Some(42.5);
        insert_external_run(&mut c, &external(p, "inv-1", &counts), &[prod]).unwrap();
        let mut dev = result(uid, "success");
        let later = "2026-12-12T10:00:00.000Z";
        dev.completed_at = Some(later.into());
        for _ in 0..60 {
            local_run(&mut c, p, later, std::slice::from_ref(&dev));
        }
        let last = local_run(&mut c, p, later, &[dev]);
        let hist = node_history(&c, p, uid).unwrap();
        assert_eq!(hist.len(), 62);
        assert_eq!(hist[0].run_id, last);
        let oldest = hist.last().unwrap();
        assert_eq!(oldest.source, "prod");
        assert_eq!(oldest.execution_time, Some(42.5));
        assert!(oldest.run_started_at.is_some());
    }

    #[test]
    fn queued_runs_list_first() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let done = local_run(&mut c, p, "2026-12-10T10:00:00.000Z", &[]);
        let queued = insert_run(
            &c,
            &NewRun {
                project_id: p,
                command: "build",
                target: None,
                deferred: false,
                status: "queued",
                started_at: None,
            },
        )
        .unwrap();
        let ids: Vec<RunId> = list_runs(&c, p, 10).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![queued, done]);
    }

    #[test]
    fn env_overrides_set_replace_remove() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let q = insert_project(&c, "/b", "b").unwrap().unwrap();
        set_env_override(&c, p, "B", Some("1")).unwrap();
        set_env_override(&c, p, "A", Some("x")).unwrap();
        set_env_override(&c, p, "B", Some("2")).unwrap();
        set_env_override(&c, q, "A", Some("other")).unwrap();
        assert_eq!(
            env_overrides(&c, p).unwrap(),
            vec![("A".into(), "x".into()), ("B".into(), "2".into())]
        );
        set_env_override(&c, p, "A", None).unwrap();
        assert_eq!(
            env_overrides(&c, p).unwrap(),
            vec![("B".into(), "2".into())]
        );
        assert_eq!(env_overrides(&c, q).unwrap().len(), 1, "per project");
    }

    #[test]
    fn locations_and_seen_files() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        assert!(add_location(&c, p, "prod", "/mnt/prod").unwrap());
        assert!(!add_location(&c, p, "prod", "/elsewhere").unwrap());
        set_location_scan(
            &c,
            p,
            "prod",
            "2026-12-11T09:00:00.000Z",
            r#"{"imported":2}"#,
            true,
        )
        .unwrap();
        let l = list_locations(&c, p).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].path, "/mnt/prod");
        assert_eq!(l[0].last_scan_json.as_deref(), Some(r#"{"imported":2}"#));

        assert!(!seen_file(&c, p, "/mnt/prod/run/results/a.parquet", 10, 100).unwrap());
        mark_file(&c, p, "/mnt/prod/run/results/a.parquet", 10, 100).unwrap();
        assert!(seen_file(&c, p, "/mnt/prod/run/results/a.parquet", 10, 100).unwrap());
        assert!(!seen_file(&c, p, "/mnt/prod/run/results/a.parquet", 11, 100).unwrap());
        mark_file(&c, p, "/mnt/prod/run/results/a.parquet", 11, 101).unwrap();
        assert!(seen_file(&c, p, "/mnt/prod/run/results/a.parquet", 11, 101).unwrap());

        remove_location(&c, p, "prod").unwrap();
        assert!(list_locations(&c, p).unwrap().is_empty());
    }

    #[test]
    fn deleting_a_project_cascades() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        local_run(
            &mut c,
            p,
            "2026-12-10T10:00:00.000Z",
            &[result("model.x.a", "success")],
        );
        let counts = BTreeMap::new();
        insert_external_run(&mut c, &external(p, "inv-1", &counts), &[]).unwrap();
        let h = HealthRow {
            kind: "drift".into(),
            ran_at: "x".into(),
            status: "warn".into(),
            payload_json: "{}".into(),
        };
        upsert_health(&c, p, &h).unwrap();
        add_location(&c, p, "prod", "/mnt/prod").unwrap();
        mark_file(&c, p, "/mnt/prod/x.parquet", 1, 1).unwrap();

        delete_project(&c, p).unwrap();
        for table in [
            "runs",
            "node_results",
            "health_checks",
            "artifact_locations",
            "location_files",
        ] {
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table} still has rows");
        }
    }

    fn line(level: &str, code: &str, node: Option<&str>, msg: &str) -> LogLine {
        LogLine {
            ts: Some("2026-12-10T10:00:00.000Z".into()),
            level: level.into(),
            code: Some(code.into()),
            event: Some("Event".into()),
            unique_id: node.map(String::from),
            message: msg.into(),
        }
    }

    #[test]
    fn log_lines_kept_for_the_newest_runs_only() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let other = insert_project(&c, "/b", "b").unwrap().unwrap();
        let theirs = local_run(&mut c, other, "2026-01-01T00:00:00.000Z", &[]);
        insert_log_lines(&c, theirs, other, &[line("info", "A", None, "x")]).unwrap();
        let ids: Vec<RunId> = (0..LOG_RUNS_KEEP + 2)
            .map(|i| {
                let at = format!("2026-11-{:02}T{:02}:00:00.000Z", 1 + i / 24, i % 24);
                let id = local_run(&mut c, p, &at, &[]);
                insert_log_lines(&c, id, p, &[line("info", "A", None, "x")]).unwrap();
                id
            })
            .collect();
        assert!(!has_log_lines(&c, ids[0]).unwrap(), "oldest pruned");
        assert!(!has_log_lines(&c, ids[1]).unwrap());
        assert!(has_log_lines(&c, ids[2]).unwrap());
        assert!(has_log_lines(&c, *ids.last().unwrap()).unwrap());
        let kept: i64 = c
            .query_row(
                "SELECT COUNT(DISTINCT run_id) FROM log_lines WHERE project_id = ?1",
                [p],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, LOG_RUNS_KEEP);
        assert!(
            has_log_lines(&c, theirs).unwrap(),
            "other projects untouched"
        );
        // an old run attached late is pruned at once
        let late = local_run(&mut c, p, "2026-10-01T00:00:00.000Z", &[]);
        insert_log_lines(&c, late, p, &[line("info", "A", None, "x")]).unwrap();
        assert!(!has_log_lines(&c, late).unwrap());
    }

    #[test]
    fn log_lines_costs_and_diagnostics_round_trip() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let id = local_run(
            &mut c,
            p,
            "2026-12-10T10:00:00.000Z",
            &[result("model.x.a", "error"), result("model.x.b", "success")],
        );
        assert!(!has_log_lines(&c, id).unwrap());
        let lines = vec![
            line("info", "Q011", Some("model.x.a"), "Started model a"),
            line("error", "1308", Some("model.x.a"), "Database Error\n  boom"),
            line("warn", "1097", None, "Unused config path"),
        ];
        insert_log_lines(&c, id, p, &lines).unwrap();
        assert!(has_log_lines(&c, id).unwrap());
        assert_eq!(log_lines(&c, id).unwrap(), lines);
        // replacing keeps the newest LOG_CAP
        let many: Vec<LogLine> = (0..LOG_CAP + 3)
            .map(|i| line("info", "Q", None, &i.to_string()))
            .collect();
        insert_log_lines(&c, id, p, &many).unwrap();
        let stored = log_lines(&c, id).unwrap();
        assert_eq!(stored.len(), LOG_CAP);
        assert_eq!(stored[0].message, "3");
        insert_log_lines(&c, id, p, &lines).unwrap();

        let diag = diag_lines(&c, p, "2026-12-01T00:00:00Z").unwrap();
        assert_eq!(diag.len(), 2, "warn and error only");
        assert!(diag.iter().all(|d| d.run_id == id && d.source == LOCAL));
        assert!(diag_lines(&c, p, "2026-12-11T00:00:00Z")
            .unwrap()
            .is_empty());

        let mut costs = BTreeMap::new();
        costs.insert(
            "model.x.b".to_string(),
            NodeCost {
                query_id: Some("q-1".into()),
                rows_affected: Some(10),
                bytes: None,
            },
        );
        set_node_costs(&c, id, &costs).unwrap();
        // an unknown value later doesn't wipe a known one
        costs.get_mut("model.x.b").unwrap().query_id = None;
        costs.get_mut("model.x.b").unwrap().bytes = Some(99);
        set_node_costs(&c, id, &costs).unwrap();
        let got = node_costs(&c, id).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(
            got["model.x.b"],
            NodeCost {
                query_id: Some("q-1".into()),
                rows_affected: Some(10),
                bytes: Some(99)
            }
        );
        let pts = result_points(&c, p, LOCAL, "2026-12-01T00:00:00Z").unwrap();
        assert_eq!(pts.len(), 2);
        assert_eq!(
            pts.iter()
                .find(|x| x.unique_id == "model.x.b")
                .unwrap()
                .cost
                .query_id
                .as_deref(),
            Some("q-1")
        );
        assert!(result_points(&c, p, "prod", "2026-12-01T00:00:00Z")
            .unwrap()
            .is_empty());
        assert_eq!(result_sources(&c, p).unwrap(), vec![LOCAL]);

        delete_project(&c, p).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM log_lines", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "log lines go with their runs");
    }

    fn fresh(uid: &str, status: &str, age: f64) -> FreshnessRow {
        FreshnessRow {
            unique_id: uid.into(),
            name: name_of(uid),
            status: status.into(),
            max_loaded_at: None,
            age_secs: Some(age),
            warn_after: Some(3600.0),
            error_after: Some(7200.0),
            message: None,
        }
    }

    #[test]
    fn freshness_history_per_source_and_table() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let a = "source.x.raw.a";
        insert_freshness(
            &c,
            p,
            "prod",
            "2026-12-10T08:00:00Z",
            &[fresh(a, "pass", 60.0)],
        )
        .unwrap();
        insert_freshness(
            &c,
            p,
            "prod",
            "2026-12-10T06:00:00Z",
            &[fresh(a, "warn", 4000.0)],
        )
        .unwrap();
        // the same check read twice is stored once
        insert_freshness(
            &c,
            p,
            "prod",
            "2026-12-10T08:00:00Z",
            &[fresh(a, "pass", 60.0)],
        )
        .unwrap();
        insert_freshness(
            &c,
            p,
            LOCAL,
            "2026-12-10T09:00:00Z",
            &[fresh(a, "error", 9000.0)],
        )
        .unwrap();
        let h = freshness_history(&c, p).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(
            (h[0].source.as_str(), h[1].source.as_str()),
            (LOCAL, "prod")
        );
        let prod = &h[1];
        assert_eq!(prod.name, "a");
        assert_eq!(
            prod.points
                .iter()
                .map(|x| x.status.as_str())
                .collect::<Vec<_>>(),
            vec!["warn", "pass"],
            "oldest first"
        );
        assert_eq!(prod.error_after, Some(7200.0));

        for i in 0..(FRESHNESS_KEEP + 5) {
            let at = format!("2026-11-{:02}T{:02}:00:00Z", 1 + i / 24, i % 24);
            insert_freshness(&c, p, "prod", &at, &[fresh(a, "pass", 1.0)]).unwrap();
        }
        let h = freshness_history(&c, p).unwrap();
        assert_eq!(h[1].points.len() as i64, FRESHNESS_KEEP);
        assert_eq!(
            h[1].points.last().unwrap().checked_at,
            "2026-12-10T08:00:00Z"
        );
        assert_eq!(h[0].points.len(), 1, "other sources untouched");
    }

    #[test]
    fn invocation_lookup_and_compare_default() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let nodes = [
            result("model.x.a", "success"),
            result("model.x.b", "success"),
            result("model.x.c", "success"),
        ];
        local_run(&mut c, p, "2026-12-09T10:00:00.000Z", &nodes[..2]);
        let mine = local_run(&mut c, p, "2026-12-10T10:00:00.000Z", &nodes);
        assert_eq!(
            compare_default(&c, mine).unwrap(),
            None,
            "ruling 25: same-source runs are never the default"
        );
        let counts = BTreeMap::new();
        // a newer ci run sharing every node, then an older prod run sharing 2 of 3
        let mut ci = external(p, "inv-ci", &counts);
        ci.source = "ci";
        ci.started_at = Some("2026-12-09T06:00:00.000Z");
        insert_external_run(&mut c, &ci, &nodes).unwrap();
        let ci_id = run_for_invocation(&c, p, "inv-ci", "ci").unwrap().unwrap();
        let picked = compare_default(&c, mine).unwrap().unwrap();
        assert_eq!((picked.run_id, picked.shared, picked.total), (ci_id, 3, 3));
        let mut prod = external(p, "inv-prod", &counts);
        prod.started_at = Some("2026-12-08T06:00:00.000Z");
        insert_external_run(&mut c, &prod, &nodes[1..]).unwrap();
        let prod_id = run_for_invocation(&c, p, "inv-prod", "prod")
            .unwrap()
            .unwrap();
        let picked = compare_default(&c, mine).unwrap().unwrap();
        assert_eq!(
            (
                picked.run_id,
                picked.source.as_str(),
                picked.shared,
                picked.total
            ),
            (prod_id, "prod", 2, 3),
            "prod first, even when older"
        );
        // under half shared: not picked
        let mut thin = external(p, "inv-thin", &counts);
        thin.started_at = Some("2026-12-11T06:00:00.000Z");
        insert_external_run(&mut c, &thin, &nodes[..1]).unwrap();
        assert_eq!(compare_default(&c, mine).unwrap().unwrap().run_id, prod_id);
        assert_eq!(run_for_invocation(&c, p, "nope", "prod").unwrap(), None);
        assert_eq!(compare_default(&c, 999).unwrap(), None);
    }

    #[test]
    fn project_insert_is_idempotent() {
        let c = conn();
        assert!(insert_project(&c, "/a", "a").unwrap().is_some());
        assert!(insert_project(&c, "/a", "a").unwrap().is_none());
        assert_eq!(list_projects(&c).unwrap().len(), 1);
    }

    #[test]
    fn query_history_keeps_newest_100() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        for i in 0..120 {
            add_query(&c, p, &format!("select {i}"), Some(10), Some(100), i == 118).unwrap();
        }
        // a repeat of the newest updates its row: new stats, no new entry
        add_query(&c, p, "select 119", None, None, false).unwrap();
        let h = query_history(&c, p).unwrap();
        assert_eq!(h.len(), 100);
        assert_eq!(h[0].sql, "select 119");
        assert_eq!((h[0].elapsed_ms, h[0].rows), (None, None));
        assert_eq!(h[1].sql, "select 118");
        assert_eq!((h[1].elapsed_ms, h[1].rows), (Some(10), Some(100)));
        assert!(h[1].truncated, "the rows filled the limit");
        assert!(!h[2].truncated);
        assert_eq!(h[99].sql, "select 20");
    }

    #[test]
    fn saving_a_draft_keeps_it_once() {
        let c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        add_query(&c, p, "select 1", Some(10), Some(1), false).unwrap();
        add_query(&c, p, "select 2", Some(10), Some(1), false).unwrap();
        // already in the history (not the newest): left alone, stats kept
        save_draft(&c, p, "select 1").unwrap();
        let h = query_history(&c, p).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[1].elapsed_ms, Some(10));
        save_draft(&c, p, "select 3").unwrap();
        let h = query_history(&c, p).unwrap();
        assert_eq!((h[0].sql.as_str(), h[0].elapsed_ms), ("select 3", None));
    }

    #[test]
    fn latest_status_is_newest_run() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let mk = |status: &str| NodeResult {
            unique_id: "model.x.a".into(),
            name: "a".into(),
            resource_type: "model".into(),
            status: status.into(),
            thread: None,
            started_at: None,
            completed_at: None,
            execution_time: Some(1.0),
            message: None,
            failures: None,
        };
        for status in ["error", "success"] {
            let id = insert_run(
                &c,
                &NewRun {
                    project_id: p,
                    command: "build",
                    target: None,
                    deferred: false,
                    status: "running",
                    started_at: None,
                },
            )
            .unwrap();
            let f = FinishedRun {
                status: "success".into(),
                started_at: None,
                finished_at: crate::util::now(),
                counts: BTreeMap::new(),
                total: None,
                exit_code: Some(0),
                git_commit: None,
                critical_path: vec![],
                log: vec!["x".into(); LOG_CAP + 10],
                log_nodes: vec![None; LOG_CAP + 10],
                invocation_id: Some(format!("inv-{status}")),
            };
            finish_run(&mut c, id, p, &f, &[mk(status)]).unwrap();
        }
        let l = latest_statuses(&c, p).unwrap();
        assert_eq!(l["model.x.a"].status.status, "success");
        assert!(has_invocation(&c, p, "inv-error").unwrap());
        let run = get_run(&c, 2).unwrap().unwrap();
        assert_eq!(run.log.len(), LOG_CAP);
        assert_eq!(node_history(&c, p, "model.x.a").unwrap().len(), 2);
    }

    #[test]
    fn message_and_failures_reach_the_latest_status_and_the_run_list() {
        let mut c = conn();
        let p = insert_project(&c, "/a", "a").unwrap().unwrap();
        let mut model = result("model.x.a", "error");
        model.message = Some("Database Error in model a\n  division by zero".into());
        model.completed_at = Some("2026-12-10T10:00:02.000Z".into());
        let mut test = result("test.x.unique_a_id", "fail");
        test.message = Some("Got 3 results, configured to fail if != 0".into());
        test.failures = Some(3);
        test.completed_at = Some("2026-12-10T10:00:01.000Z".into());
        let mut passing = result("test.x.not_null_a_id", "pass");
        passing.failures = Some(0);
        let id = local_run(
            &mut c,
            p,
            "2026-12-10T10:00:00.000Z",
            &[model, test, passing],
        );

        let latest = latest_statuses(&c, p).unwrap();
        let t = &latest["test.x.unique_a_id"].status;
        assert_eq!(t.failures, Some(3));
        assert_eq!(t.run_id, Some(id));
        assert_eq!(
            t.message.as_deref(),
            Some("Got 3 results, configured to fail if != 0")
        );
        assert_eq!(latest["test.x.not_null_a_id"].status.failures, Some(0));
        assert!(latest["model.x.a"]
            .status
            .message
            .as_deref()
            .unwrap()
            .starts_with("Database Error"));

        let stored = node_results(&c, id).unwrap();
        let t = stored
            .iter()
            .find(|r| r.unique_id == "test.x.unique_a_id")
            .unwrap();
        assert_eq!(t.failures, Some(3));

        // the test failed first, by completion time
        let runs = list_runs(&c, p, 10).unwrap();
        let first = runs[0].first_failure.as_ref().unwrap();
        assert_eq!(
            (first.unique_id.as_str(), first.name.as_str()),
            ("test.x.unique_a_id", "unique_a_id")
        );
        let ok = local_run(
            &mut c,
            p,
            "2026-12-10T11:00:00.000Z",
            &[result("model.x.a", "success")],
        );
        let runs = list_runs(&c, p, 10).unwrap();
        assert_eq!(runs[0].id, ok);
        assert_eq!(runs[0].first_failure, None);
        assert_eq!(
            get_run(&c, ok).unwrap().unwrap().git_commit.as_deref(),
            Some("abc")
        );
    }
}
