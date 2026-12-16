//! The My dev base (spec D9): a manifest at `<cache>/projects/<id>/my-dev/manifest.json` that
//! stands for what is in your dev schema. That folder is the base's `--state`, as the defer
//! folder is Production's.
//!
//! After a local `build` or `run` started in loupe on the project's own target, whose artifacts
//! are its own, the snapshot is merged, not copied: a `--select` build only puts the nodes it
//! built into dev, so a copy of the whole manifest would hide exactly the stale models My dev
//! exists to show. Per node that leaves a relation (model, seed, snapshot), the snapshot keeps the
//! entry it had, and takes the new manifest's entry only for nodes this run built successfully.
//! That holds for runs that failed or were cancelled too: what succeeded is in dev. An ephemeral
//! model counts as built when a model built from it (directly or through other ephemerals)
//! succeeded. Everything else (tests, macros, sources, exposures, metadata) comes from the newest
//! manifest, so it is judged against current code. A node never built from loupe is absent, so it
//! shows as new against My dev: it is not in dev yet.
//!
//! Plain filesystem and JSON work and the rule for which runs count; the glue is in
//! `core/changes.rs`.

use crate::dbt::runner;
use crate::types::ProjectId;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MANIFEST: &str = "manifest.json";
const TMP: &str = ".manifest.json.tmp";
/// Resource types whose build leaves a relation in the dev schema.
const RELATIONS: [&str; 3] = ["model", "seed", "snapshot"];

/// `<cache>/projects/<id>/my-dev`.
pub fn dir(cache: &Path, project: ProjectId) -> PathBuf {
    cache
        .join("projects")
        .join(project.to_string())
        .join("my-dev")
}

/// The snapshot folder, when it holds a manifest.
pub fn existing(cache: &Path, project: ProjectId) -> Option<PathBuf> {
    let d = dir(cache, project);
    d.join(MANIFEST).is_file().then_some(d)
}

/// Whether a finished run can update the snapshot, from the argv dbt was started with (no
/// `dbt`): a `build` or `run` that is not `--empty` and not a Health check. The caller also
/// checks the target and that the artifacts are this run's own.
pub fn counts(args: &[String], health_check: bool) -> bool {
    let empty = args
        .iter()
        .any(|a| a == "--empty" || a.starts_with("--empty="));
    !health_check && !empty && matches!(runner::subcommand(args), Some("build" | "run"))
}

fn is_relation(node: &Value) -> bool {
    node.get("resource_type")
        .and_then(Value::as_str)
        .is_some_and(|t| RELATIONS.contains(&t))
}

fn is_ephemeral(node: &Value) -> bool {
    node.pointer("/config/materialized").and_then(Value::as_str) == Some("ephemeral")
}

fn nodes_of(m: &Value) -> Option<&Map<String, Value>> {
    m.get("nodes").and_then(Value::as_object)
}

/// `built` plus every ephemeral model a built node selects from, directly or through other
/// ephemerals: dbt never lists ephemerals as built, but their SQL went into the built relation.
fn with_ephemerals(nodes: &Map<String, Value>, built: &HashSet<String>) -> HashSet<String> {
    let mut out = built.clone();
    let mut todo: Vec<&str> = built.iter().map(String::as_str).collect();
    while let Some(id) = todo.pop() {
        let parents = nodes
            .get(id)
            .and_then(|n| n.pointer("/depends_on/nodes"))
            .and_then(Value::as_array);
        for p in parents.into_iter().flatten().filter_map(Value::as_str) {
            if nodes.get(p).is_some_and(is_ephemeral) && out.insert(p.to_string()) {
                todo.push(p);
            }
        }
    }
    out
}

/// The new snapshot: `new` with its relation nodes taken from `prev`, except the ones in `built`
/// (this run's successful results, plus the ephemerals they use), which come from `new`. See the
/// module docs. Errors when `new` has no `nodes`: that is not a manifest to merge.
pub fn merge(
    prev: Option<&Value>,
    mut new: Value,
    built: &HashSet<String>,
) -> Result<Value, String> {
    let Some(new_nodes) = nodes_of(&new) else {
        return Err("the new manifest has no nodes".into());
    };
    let built = with_ephemerals(new_nodes, built);
    let mut nodes: Map<String, Value> = new_nodes
        .iter()
        .filter(|(_, n)| !is_relation(n))
        .map(|(k, n)| (k.clone(), n.clone()))
        .collect();
    if let Some(prev_nodes) = prev.and_then(nodes_of) {
        for (k, n) in prev_nodes.iter().filter(|(_, n)| is_relation(n)) {
            nodes.insert(k.clone(), n.clone());
        }
    }
    for (k, n) in new_nodes
        .iter()
        .filter(|(k, n)| built.contains(*k) && is_relation(n))
    {
        nodes.insert(k.clone(), n.clone());
    }
    new["nodes"] = Value::Object(nodes);
    Ok(new)
}

/// Step one of an update: merges `target/manifest.json` into the snapshot in `dest` (see
/// [`merge`]) and writes the result, synced to disk, to a temporary file in `dest`. Nothing the
/// base reads changes until [`commit`]. Refuses when the manifest is not from `invocation_id`
/// (another dbt call wrote it since), and when the old snapshot exists but cannot be read, so a
/// merge never silently drops what is in dev.
pub fn prepare(
    target: &Path,
    dest: &Path,
    built: &HashSet<String>,
    invocation_id: &str,
) -> io::Result<PathBuf> {
    let new: Value = serde_json::from_slice(&std::fs::read(target.join(MANIFEST))?)?;
    let inv = new
        .pointer("/metadata/invocation_id")
        .and_then(Value::as_str);
    if inv != Some(invocation_id) {
        return Err(io::Error::other(format!(
            "target/manifest.json is from invocation {}, not this run's {invocation_id}",
            inv.unwrap_or("(none)")
        )));
    }
    let prev: Option<Value> = match std::fs::read(dest.join(MANIFEST)) {
        Ok(b) => Some(serde_json::from_slice(&b).map_err(|e| {
            io::Error::other(format!("the snapshot is unreadable, so it was kept: {e}"))
        })?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let merged = merge(prev.as_ref(), new, built).map_err(io::Error::other)?;
    std::fs::create_dir_all(dest)?;
    let tmp = dest.join(TMP);
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(&merged)?)?;
    f.sync_all()?;
    Ok(tmp)
}

/// Step two: moves the prepared file over the snapshot and syncs the folder.
pub fn commit(tmp: &Path, dest: &Path) -> io::Result<()> {
    std::fs::rename(tmp, dest.join(MANIFEST))?;
    // the rename itself is durable once the folder is synced; not every platform allows it
    if let Ok(d) = std::fs::File::open(dest) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn c(cmd: &str, health: bool) -> bool {
        // as the runner starts it: the user's words plus what final_args adds
        let mut a = shell_words::split(cmd).unwrap();
        a.extend(["--log-format", "json", "--target", "dev"].map(String::from));
        counts(&a, health)
    }

    #[test]
    fn only_builds_and_runs_count() {
        assert!(c("build", false));
        assert!(c("run -s stg_orders+", false));
        assert!(c("build -s a --defer --favor-state --state /prod", false));
        assert!(c("--target dev build", false), "options before the verb");
        assert!(c("--debug build", false));
        assert!(!c("build --empty", false));
        assert!(!c("run -s a --empty=true", false));
        assert!(c("build --empty-catalog", false));
        for other in [
            "test",
            "seed",
            "compile",
            "show -s a",
            "retry",
            "--target build",
        ] {
            assert!(!c(other, false), "{other}");
        }
        assert!(!c("build", true), "a Health check");
    }

    fn node(kind: &str, checksum: &str) -> Value {
        let mat = if kind == "ephemeral" {
            "ephemeral"
        } else {
            "table"
        };
        let kind = if kind == "ephemeral" { "model" } else { kind };
        json!({
            "resource_type": kind,
            "config": {"materialized": mat},
            "checksum": {"name": "sha256", "checksum": checksum},
            "depends_on": {"nodes": []}
        })
    }

    fn manifest(tag: &str, nodes: &[(&str, &str)]) -> Value {
        let nodes: Map<String, Value> = nodes
            .iter()
            .map(|(id, kind)| (id.to_string(), node(kind, &format!("{id}@{tag}"))))
            .collect();
        json!({
            "metadata": {"generated_at": tag, "invocation_id": tag},
            "nodes": nodes,
            "macros": {"macro.p.m": {"macro_sql": tag}},
            "sources": {"source.p.s.t": {"tag": tag}},
        })
    }

    fn checksum(m: &Value, id: &str) -> Option<String> {
        m["nodes"]
            .get(id)
            .map(|n| n["checksum"]["checksum"].as_str().unwrap().to_string())
    }

    fn built(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    const ALL: [(&str, &str); 5] = [
        ("model.p.a", "model"),
        ("model.p.b", "model"),
        ("seed.p.raw", "seed"),
        ("snapshot.p.snap", "snapshot"),
        ("test.p.not_null_a", "test"),
    ];

    #[test]
    fn first_partial_snapshot_omits_unbuilt_nodes() {
        let new = manifest("v1", &ALL);
        let m = merge(None, new, &built(&["model.p.a", "test.p.not_null_a"])).unwrap();
        assert_eq!(checksum(&m, "model.p.a").as_deref(), Some("model.p.a@v1"));
        for unbuilt in ["model.p.b", "seed.p.raw", "snapshot.p.snap"] {
            assert_eq!(checksum(&m, unbuilt), None, "{unbuilt} is not in dev yet");
        }
        // tests, macros, sources and metadata come from the newest manifest
        assert_eq!(
            checksum(&m, "test.p.not_null_a").as_deref(),
            Some("test.p.not_null_a@v1")
        );
        assert_eq!(m["metadata"]["generated_at"], "v1");
        assert_eq!(m["macros"]["macro.p.m"]["macro_sql"], "v1");
    }

    #[test]
    fn partial_build_merges_only_the_built_nodes() {
        let prev = manifest("v1", &ALL);
        let new = manifest("v2", &ALL);
        let m = merge(Some(&prev), new, &built(&["model.p.b", "seed.p.raw"])).unwrap();
        assert_eq!(checksum(&m, "model.p.b").as_deref(), Some("model.p.b@v2"));
        assert_eq!(checksum(&m, "seed.p.raw").as_deref(), Some("seed.p.raw@v2"));
        assert_eq!(checksum(&m, "model.p.a").as_deref(), Some("model.p.a@v1"));
        assert_eq!(
            checksum(&m, "snapshot.p.snap").as_deref(),
            Some("snapshot.p.snap@v1")
        );
        // not built, but a test leaves no relation: always the current definition
        assert_eq!(
            checksum(&m, "test.p.not_null_a").as_deref(),
            Some("test.p.not_null_a@v2")
        );
        assert_eq!(m["sources"]["source.p.s.t"]["tag"], "v2");
    }

    #[test]
    fn an_errored_or_skipped_node_keeps_its_old_entry() {
        // `built` holds successful results only: a and the snapshot errored or were skipped
        let prev = manifest("v1", &ALL);
        let new = manifest("v2", &ALL);
        let m = merge(Some(&prev), new, &built(&["model.p.b"])).unwrap();
        assert_eq!(checksum(&m, "model.p.a").as_deref(), Some("model.p.a@v1"));
        assert_eq!(
            checksum(&m, "snapshot.p.snap").as_deref(),
            Some("snapshot.p.snap@v1")
        );
        // and one absent before stays absent
        let m = merge(None, manifest("v2", &ALL), &built(&["model.p.b"])).unwrap();
        assert_eq!(checksum(&m, "model.p.a"), None);
    }

    #[test]
    fn a_node_removed_from_the_project_stays_while_its_relation_is_in_dev() {
        let prev = manifest("v1", &ALL);
        let new = manifest("v2", &ALL[1..]);
        let m = merge(Some(&prev), new, &built(&["model.p.b"])).unwrap();
        assert_eq!(checksum(&m, "model.p.a").as_deref(), Some("model.p.a@v1"));
    }

    #[test]
    fn a_manifest_without_nodes_is_an_error() {
        let e = merge(None, json!({"metadata": {}}), &built(&[])).unwrap_err();
        assert!(e.contains("no nodes"), "{e}");
    }

    #[test]
    fn ephemerals_count_as_built_through_the_models_built_from_them() {
        // eph_a <- eph_b <- table_c (built); eph_x <- table_y (errored); eph_z unused
        let ids = [
            ("model.p.eph_a", "ephemeral"),
            ("model.p.eph_b", "ephemeral"),
            ("model.p.table_c", "model"),
            ("model.p.eph_x", "ephemeral"),
            ("model.p.table_y", "model"),
            ("model.p.eph_z", "ephemeral"),
        ];
        let mut new = manifest("v1", &ids);
        let dep = |m: &mut Value, child: &str, parent: &str| {
            m["nodes"][child]["depends_on"]["nodes"] = json!([parent]);
        };
        dep(&mut new, "model.p.eph_b", "model.p.eph_a");
        dep(&mut new, "model.p.table_c", "model.p.eph_b");
        dep(&mut new, "model.p.table_y", "model.p.eph_x");
        let m = merge(None, new, &built(&["model.p.table_c"])).unwrap();
        for yes in ["model.p.eph_a", "model.p.eph_b", "model.p.table_c"] {
            assert!(checksum(&m, yes).is_some(), "{yes}");
        }
        for no in ["model.p.eph_x", "model.p.table_y", "model.p.eph_z"] {
            assert_eq!(checksum(&m, no), None, "{no}");
        }
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let t = d.path().join("target");
        std::fs::create_dir_all(&t).unwrap();
        let dest = dir(&d.path().join("cache"), 3);
        (d, t, dest)
    }

    fn write(t: &Path, m: &Value) {
        std::fs::write(t.join(MANIFEST), m.to_string()).unwrap();
    }

    fn read(dir: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(MANIFEST)).unwrap()).unwrap()
    }

    fn update(t: &Path, dest: &Path, ids: &[&str], inv: &str) -> io::Result<()> {
        let tmp = prepare(t, dest, &built(ids), inv)?;
        commit(&tmp, dest)
    }

    #[test]
    fn prepare_then_commit_merges_into_the_snapshot() {
        let (d, t, dest) = setup();
        assert_eq!(existing(&d.path().join("cache"), 3), None);
        write(&t, &manifest("v1", &ALL));
        let tmp = prepare(&t, &dest, &built(&["model.p.a"]), "v1").unwrap();
        assert_eq!(
            existing(&d.path().join("cache"), 3),
            None,
            "not before commit"
        );
        commit(&tmp, &dest).unwrap();
        let got = existing(&d.path().join("cache"), 3).unwrap();
        assert!(got.ends_with("projects/3/my-dev"));
        assert_eq!(checksum(&read(&got), "model.p.b"), None);
        write(&t, &manifest("v2", &ALL));
        update(&t, &dest, &["model.p.b"], "v2").unwrap();
        let m = read(&got);
        assert_eq!(checksum(&m, "model.p.a").as_deref(), Some("model.p.a@v1"));
        assert_eq!(checksum(&m, "model.p.b").as_deref(), Some("model.p.b@v2"));
        assert!(!got.join(TMP).exists());
    }

    #[test]
    fn a_manifest_from_another_invocation_is_refused() {
        let (_d, t, dest) = setup();
        write(&t, &manifest("v1", &ALL));
        let e = update(&t, &dest, &["model.p.a"], "other").unwrap_err();
        assert!(e.to_string().contains("not this run's"), "{e}");
        assert!(!dest.join(MANIFEST).exists());
    }

    #[test]
    fn an_unreadable_old_snapshot_is_kept_not_overwritten() {
        let (_d, t, dest) = setup();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join(MANIFEST), "{ half a file").unwrap();
        write(&t, &manifest("v1", &ALL));
        let e = update(&t, &dest, &["model.p.a"], "v1").unwrap_err();
        assert!(e.to_string().contains("unreadable"), "{e}");
        assert_eq!(
            std::fs::read_to_string(dest.join(MANIFEST)).unwrap(),
            "{ half a file"
        );
    }

    #[test]
    fn a_missing_or_empty_manifest_fails_and_keeps_the_old_snapshot() {
        let (_d, t, dest) = setup();
        write(&t, &manifest("old", &ALL));
        update(&t, &dest, &["model.p.a"], "old").unwrap();
        write(&t, &json!({"metadata": {"invocation_id": "new"}}));
        assert!(update(&t, &dest, &["model.p.a"], "new").is_err());
        std::fs::remove_file(t.join(MANIFEST)).unwrap();
        assert!(update(&t, &dest, &["model.p.a"], "new").is_err());
        assert_eq!(read(&dest)["metadata"]["generated_at"], "old");
    }
}
