//! Production target folders (ruling 14). dagster-dbt gives every invocation its own
//! `$DBT_TARGET_PATH/<op>-<runid7>-<uuid7>/`, which a location may hold as `**/target/*/`:
//! `run_results.json`, `sources.json`, `dbt.log` (JSON lines) and `query_log.sql`.
//!
//! Each folder joins its imported run through `invocation_id` (run_results.json
//! `metadata.invocation_id`). `sources.json` becomes freshness history whether or not a run
//! matches. Shapes recorded from dbt-fusion 2.0.0-preview.218 (`tests/fixtures/target_folders`).
//!
//! Pure and blocking; the store side lives in `core/locations.rs`.

use crate::artifacts::run_results::RunResults;
use crate::health::freshness::{self, SourcesManifest};
use crate::types::{FreshnessRow, NodeCost};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const RUN_RESULTS: &str = "run_results.json";
pub const SOURCES: &str = "sources.json";
pub const DBT_LOG: &str = "dbt.log";
pub const QUERY_LOG: &str = "query_log.sql";

/// A file of a target folder, as last seen on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetFile {
    pub path: PathBuf,
    pub size: i64,
    /// Unix seconds.
    pub mtime: i64,
}

/// One `**/target/<folder>/` with the files loupe reads from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetDir {
    pub path: PathBuf,
    pub run_results: Option<TargetFile>,
    pub sources: Option<TargetFile>,
    pub log: Option<TargetFile>,
    pub query_log: Option<TargetFile>,
}

impl TargetDir {
    pub fn files(&self) -> impl Iterator<Item = &TargetFile> {
        [&self.run_results, &self.sources, &self.log, &self.query_log]
            .into_iter()
            .flatten()
    }
}

fn file_of(p: &Path) -> Option<TargetFile> {
    let meta = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some(TargetFile {
        path: p.to_path_buf(),
        size: meta.len() as i64,
        mtime,
    })
}

/// How deep below a location's root a target folder's invocation folder may sit. The dagster
/// layout is `pod=<x>/target/<invocation>/` (depth 3); 6 leaves room for a prefix or two.
pub const MAX_DEPTH: usize = 6;

/// What a walk found: the target folders, and the folders it could not read.
#[derive(Debug, Default)]
pub struct Found {
    pub dirs: Vec<TargetDir>,
    /// "path: error" per folder that could not be listed
    pub unreadable: Vec<String>,
}

/// Every folder directly inside a folder named `target`, at most [`MAX_DEPTH`] below `root`,
/// that holds at least one of the four files. Hidden folders are skipped, and so is everything
/// inside a target folder's invocation folder (its `metadata/` parquet is the run scanner's).
pub fn find_target_dirs(root: &Path) -> Found {
    let mut out = Found::default();
    let mut walker = walkdir::WalkDir::new(root)
        .max_depth(MAX_DEPTH)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !(e.file_type().is_dir() && e.file_name().to_string_lossy().starts_with('.'))
        });
    while let Some(next) = walker.next() {
        let e = match next {
            Ok(e) => e,
            Err(err) => {
                let path = err
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                eprintln!("loupe: could not read {path}: {err}");
                out.unreadable.push(format!("{path}: {err}"));
                continue;
            }
        };
        if !e.file_type().is_dir() || e.depth() == 0 {
            continue;
        }
        let in_target = e
            .path()
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n == "target");
        if !in_target {
            continue;
        }
        walker.skip_current_dir();
        let p = e.path();
        let d = TargetDir {
            path: p.to_path_buf(),
            run_results: file_of(&p.join(RUN_RESULTS)),
            sources: file_of(&p.join(SOURCES)),
            log: file_of(&p.join(DBT_LOG)),
            query_log: file_of(&p.join(QUERY_LOG)),
        };
        if d.files().next().is_some() {
            out.dirs.push(d);
        }
    }
    out.dirs.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// A text file, non-UTF-8 bytes replaced: a production log with one bad byte is still a log.
pub fn read_lossy(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}

/// run_results.json: its invocation and, per node, what the adapter reported.
pub fn run_results(bytes: &[u8]) -> Result<(Option<String>, BTreeMap<String, NodeCost>), String> {
    let rr = RunResults::from_slice(bytes)
        .map_err(|e| format!("Could not read run_results.json: {e}"))?;
    let costs = rr
        .results
        .iter()
        .map(|r| (r.unique_id.clone(), r.cost()))
        .filter(|(_, c)| *c != NodeCost::default())
        .collect();
    Ok((rr.metadata.invocation_id, costs))
}

/// Per node, the warehouse query id of its longest query in `query_log.sql`. Each statement
/// there starts with `-- key: value` header lines; `node_id` and `query_id` read
/// `not available` when unknown (DuckDB has no query ids).
pub fn query_ids(text: &str) -> BTreeMap<String, String> {
    #[derive(Default)]
    struct Block {
        node: Option<String>,
        query: Option<String>,
        start: Option<String>,
        end: Option<String>,
    }
    let known = |v: &str| {
        let v = v.trim();
        (!v.is_empty() && v != "not available").then(|| v.to_string())
    };
    let mut blocks: Vec<Block> = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("-- ") else {
            continue;
        };
        let Some((key, value)) = rest.split_once(": ") else {
            continue;
        };
        if key == "created_at" {
            blocks.push(Block::default());
        }
        let Some(b) = blocks.last_mut() else {
            continue;
        };
        match key {
            "created_at" => b.start = Some(value.trim().to_string()),
            "finished_at" => b.end = Some(value.trim().to_string()),
            "node_id" => b.node = known(value),
            "query_id" => b.query = known(value),
            _ => {}
        }
    }
    let secs = |b: &Block| -> f64 {
        let ts = |s: &Option<String>| s.as_deref().and_then(crate::util::parse_ts);
        match (ts(&b.start), ts(&b.end)) {
            (Some(s), Some(e)) => (e - s).num_microseconds().unwrap_or(0) as f64 / 1e6,
            _ => 0.0,
        }
    };
    let mut best: BTreeMap<String, (f64, String)> = BTreeMap::new();
    for b in &blocks {
        let (Some(node), Some(query)) = (&b.node, &b.query) else {
            continue;
        };
        let s = secs(b);
        let e = best
            .entry(node.clone())
            .or_insert((f64::MIN, String::new()));
        if s > e.0 {
            *e = (s, query.clone());
        }
    }
    best.into_iter().map(|(k, (_, q))| (k, q)).collect()
}

/// The costs to store for a run: the adapter's, with the query log's ids filling in.
pub fn merge_costs(
    mut costs: BTreeMap<String, NodeCost>,
    ids: BTreeMap<String, String>,
) -> BTreeMap<String, NodeCost> {
    for (node, id) in ids {
        let c = costs.entry(node).or_default();
        if c.query_id.is_none() {
            c.query_id = Some(id);
        }
    }
    costs
}

/// sources.json as freshness history: when the check ran and its rows. `generated_at` stands in
/// for the check time; rows carry the names from `m` when it has them.
pub fn freshness_rows(
    bytes: &[u8],
    m: &SourcesManifest,
) -> Result<(String, Option<String>, Vec<FreshnessRow>), String> {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Meta {
        generated_at: Option<String>,
        invocation_id: Option<String>,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Head {
        metadata: Meta,
    }
    let head: Head =
        serde_json::from_slice(bytes).map_err(|e| format!("Could not read sources.json: {e}"))?;
    let at = head
        .metadata
        .generated_at
        .ok_or("sources.json has no generated_at.")?;
    let p = freshness::from_sources_json(bytes, m)?;
    Ok((at, head.metadata.invocation_id, p.rows))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/target_folders")
    }

    pub const BUILD_A: &str = "pod=dagster-run-a/target/build-3f9a2c1-7d41e0b";
    pub const BUILD_B: &str = "pod=dagster-run-b/target/build-8c2e7f4-a90b3d2";
    pub const FRESHNESS: &str = "pod=dagster-run-a/target/source-freshness-51be0a9-c3d7e88";

    #[test]
    fn finds_every_target_folder_with_its_files() {
        let found = find_target_dirs(&fixture_root());
        assert!(found.unreadable.is_empty());
        let dirs = found.dirs;
        let rel: Vec<String> = dirs
            .iter()
            .map(|d| crate::util::slash_path(d.path.strip_prefix(fixture_root()).unwrap()))
            .collect();
        assert_eq!(rel, vec![BUILD_A, FRESHNESS, BUILD_B]);
        let fresh = &dirs[1];
        assert!(fresh.sources.is_some() && fresh.log.is_some());
        assert!(
            fresh.run_results.is_none(),
            "freshness writes no run_results.json"
        );
        assert!(dirs[0].run_results.is_some() && dirs[0].query_log.is_some());
        // the parquet metadata folders below are no target folders
        assert!(dirs.iter().all(|d| !d.path.ends_with("metadata")));
    }

    #[test]
    fn stops_at_max_depth_and_inside_target_folders() {
        let tmp = std::env::temp_dir().join(format!("loupe-target-depth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mk = |rel: &str| {
            let d = tmp.join(rel);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(DBT_LOG), "").unwrap();
        };
        mk("a/target/inv1"); // depth 3: found
        mk("a/b/c/d/target/inv2"); // depth 6: found
        mk("a/b/c/d/e/target/inv3"); // depth 7: too deep
        mk("a/target/inv1/nested/target/inv4"); // inside a target folder: not walked
        let found = find_target_dirs(&tmp);
        let rel: Vec<String> = found
            .dirs
            .iter()
            .map(|d| crate::util::slash_path(d.path.strip_prefix(&tmp).unwrap()))
            .collect();
        assert_eq!(rel, vec!["a/b/c/d/target/inv2", "a/target/inv1"]);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn reports_unreadable_folders() {
        use std::os::unix::fs::PermissionsExt;
        let tmp =
            std::env::temp_dir().join(format!("loupe-target-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let locked = tmp.join("locked");
        std::fs::create_dir_all(locked.join("target/inv")).unwrap();
        std::fs::write(locked.join("target/inv").join(DBT_LOG), "").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let found = find_target_dirs(&tmp);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&tmp).unwrap();
        // root can read anything; elsewhere the locked folder is reported
        if found.dirs.is_empty() {
            assert_eq!(found.unreadable.len(), 1, "{:?}", found.unreadable);
            assert!(found.unreadable[0].contains("locked"));
        }
    }

    #[test]
    fn run_results_give_the_invocation_and_rows_affected() {
        let b = std::fs::read(fixture_root().join(BUILD_A).join(RUN_RESULTS)).unwrap();
        let (inv, costs) = run_results(&b).unwrap();
        assert_eq!(inv.as_deref(), Some("01a26f16-48a4-70a1-b14c-b946b796efc6"));
        let seed = &costs["seed.loupe_fixture.raw_orders"];
        assert_eq!(seed.rows_affected, Some(3));
        assert_eq!(seed.query_id, None, "DuckDB reports no query id");
        assert!(run_results(b"not json").is_err());
    }

    #[test]
    fn adapter_query_id_and_bytes() {
        let json = br#"{"metadata":{"invocation_id":"i"},"results":[
            {"unique_id":"model.p.a","status":"success","adapter_response":
              {"_message":"SUCCESS 1","rows_affected":12,"query_id":"01b2c3d4-0000-1111-0000-0001a2b3c4d5"}},
            {"unique_id":"model.p.b","status":"success","adapter_response":
              {"bytes_processed":"2048","rows_affected":-1}},
            {"unique_id":"model.p.c","status":"success","adapter_response":{}}
        ]}"#;
        let (_, costs) = run_results(json).unwrap();
        assert_eq!(
            costs["model.p.a"],
            NodeCost {
                query_id: Some("01b2c3d4-0000-1111-0000-0001a2b3c4d5".into()),
                rows_affected: Some(12),
                bytes: None
            }
        );
        assert_eq!(costs["model.p.b"].bytes, Some(2048));
        assert_eq!(costs["model.p.b"].rows_affected, None);
        assert!(
            !costs.contains_key("model.p.c"),
            "nothing known, nothing stored"
        );
    }

    #[test]
    fn query_log_from_duckdb_has_nodes_but_no_ids() {
        let t = std::fs::read_to_string(fixture_root().join(BUILD_A).join(QUERY_LOG)).unwrap();
        assert!(t.contains("-- node_id: model.loupe_fixture.stg_payments"));
        assert!(query_ids(&t).is_empty());
    }

    /// The header shape of the fixture's query_log.sql with Snowflake-style ids filled in.
    const SNOWFLAKE_LOG: &str = "\
-- created_at: 2026-12-13T06:00:00.000000+00:00
-- finished_at: 2026-12-13T06:00:00.200000+00:00
-- elapsed: 200ms
-- outcome: success
-- dialect: snowflake
-- node_id: model.p.orders
-- query_id: 01b9-short
-- desc: execute adapter call
create or replace temporary view x as select 1;
-- created_at: 2026-12-13T06:00:01.000000+00:00
-- finished_at: 2026-12-13T06:00:31.000000+00:00
-- elapsed: 30s
-- outcome: success
-- dialect: snowflake
-- node_id: model.p.orders
-- query_id: 01b9-long
-- desc: execute adapter call
create or replace table orders as select 1;
-- created_at: 2026-12-13T06:00:32.000000+00:00
-- finished_at: 2026-12-13T06:00:33.000000+00:00
-- elapsed: 1s
-- outcome: success
-- dialect: snowflake
-- node_id: not available
-- query_id: 01b9-adapter
-- desc: execute adapter call
show schemas;
";

    #[test]
    fn query_log_keeps_the_longest_query_per_node() {
        let ids = query_ids(SNOWFLAKE_LOG);
        assert_eq!(ids.len(), 1, "queries without a node are left out");
        assert_eq!(ids["model.p.orders"], "01b9-long");

        let mut adapter = BTreeMap::new();
        adapter.insert(
            "model.p.orders".to_string(),
            NodeCost {
                query_id: Some("from-adapter".into()),
                rows_affected: Some(5),
                bytes: None,
            },
        );
        let mut more = ids.clone();
        more.insert("model.p.other".into(), "01b9-other".into());
        let merged = merge_costs(adapter, more);
        assert_eq!(
            merged["model.p.orders"].query_id.as_deref(),
            Some("from-adapter")
        );
        assert_eq!(merged["model.p.orders"].rows_affected, Some(5));
        assert_eq!(
            merged["model.p.other"].query_id.as_deref(),
            Some("01b9-other")
        );
    }

    #[test]
    fn sources_json_becomes_freshness_rows() {
        let b = std::fs::read(fixture_root().join(FRESHNESS).join(SOURCES)).unwrap();
        let (at, inv, rows) = freshness_rows(&b, &SourcesManifest::default()).unwrap();
        assert_eq!(at, "2026-12-13T11:08:07.951930Z");
        assert_eq!(inv.as_deref(), Some("01a26f16-b0fe-74f0-941c-9481d4ac468b"));
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.unique_id, "source.loupe_fixture.raw.raw_payments");
        assert_eq!(r.name, "raw.raw_payments");
        assert_eq!(r.status, "warn");
        assert_eq!(r.age_secs, Some(7226.0));
        assert_eq!(r.warn_after, Some(3600.0));
        assert_eq!(r.error_after, Some(48.0 * 3600.0));
    }

    #[test]
    fn dbt_log_parses_into_stored_lines() {
        let t = std::fs::read_to_string(fixture_root().join(BUILD_B).join(DBT_LOG)).unwrap();
        let (inv, lines) = crate::dbt::log::parse_log_file(&t, 5000);
        assert_eq!(inv.as_deref(), Some("01a26f16-9aad-7913-85fd-790348182ccf"));
        assert!(
            lines.iter().all(|l| l.level != "debug"),
            "debug events are left out"
        );
        let warn = lines
            .iter()
            .find(|l| l.code.as_deref() == Some("1097"))
            .expect("the unused config path warning");
        assert_eq!(warn.level, "warn");
        assert_eq!(warn.event.as_deref(), Some("UnusedResourceConfigPath"));
        assert!(warn.unique_id.is_none());
        let err = lines
            .iter()
            .find(|l| l.code.as_deref() == Some("1308"))
            .expect("the database error");
        assert_eq!(err.level, "error");
        assert_eq!(err.unique_id.as_deref(), Some("model.loupe_fixture.broken"));
        assert!(err.ts.is_some());
        // a test that warned is logged at info; stored as warn
        let warned = lines
            .iter()
            .find(|l| l.message.contains("Warned") && l.code.as_deref() == Some("Q007"))
            .unwrap();
        assert_eq!(warned.level, "warn");
        // the failed model's result line is raised to error
        let failed = lines
            .iter()
            .find(|l| l.event.as_deref() == Some("LogModelResult") && l.message.contains("broken"))
            .unwrap();
        assert_eq!(failed.level, "error");
        // the summary keeps its lines, without the leading newline
        let done = lines
            .iter()
            .find(|l| l.event.as_deref() == Some("CommandCompleted"))
            .unwrap();
        assert!(done.message.starts_with("===="));

        let (_, capped) = crate::dbt::log::parse_log_file(&t, 3);
        assert_eq!(capped.len(), 3);
        assert_eq!(capped.last(), lines.last(), "the newest lines are kept");

        // streamed from the file, a stray non-UTF-8 byte costs nothing
        let mut bytes = std::fs::read(fixture_root().join(BUILD_B).join(DBT_LOG)).unwrap();
        bytes.extend_from_slice(b"\xff\xfe not json\n");
        let (inv, streamed) = crate::dbt::log::read_log(&bytes[..], 5000).unwrap();
        assert_eq!(inv.as_deref(), Some("01a26f16-9aad-7913-85fd-790348182ccf"));
        assert_eq!(streamed.len(), lines.len() + 1);
        assert!(streamed.last().unwrap().message.contains("not json"));
        let path = std::env::temp_dir().join(format!("loupe-lossy-{}.log", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        assert!(read_lossy(&path).unwrap().contains('\u{fffd}'));
        std::fs::remove_file(&path).unwrap();
    }
}
