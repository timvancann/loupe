//! Per-target comparisons against the last successful materialization of each node.
use super::*;
use crate::changes::{compute, plan};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::hash::Hasher;

pub(super) fn eligible(args: &[String]) -> bool {
    (my_dev::counts(args, false) || runner::subcommand(args) == Some("snapshot"))
        && !args.iter().any(|a| {
            matches!(
                a.split('=').next(),
                Some("--empty" | "--profile" | "--profiles-dir" | "--project-dir")
            )
        })
}

#[derive(Serialize, Deserialize)]
struct Definition {
    local: u64,
    full: Option<u64>,
    sql: Option<String>,
    columns: Value,
}

impl Definition {
    fn new(node: &Value, full: Option<u64>) -> Self {
        Self {
            local: plan::local_hasher(node).finish(),
            full,
            sql: node["raw_code"]
                .as_str()
                .or_else(|| node["raw_sql"].as_str())
                .map(str::to_owned),
            columns: node["columns"]
                .as_object()
                .map(|cols| {
                    Value::Object(
                        cols.iter()
                            .map(|(name, col)| {
                                (
                                    name.clone(),
                                    serde_json::json!({"data_type":col["data_type"]}),
                                )
                            })
                            .collect(),
                    )
                })
                .unwrap_or_default(),
        }
    }

    fn compare(&self, node: &Value, full: Option<u64>) -> &'static str {
        if self.local != plan::local_hasher(node).finish() {
            "modified"
        } else if self.full.is_none() || full.is_none() {
            "unavailable"
        } else if self.full != full {
            "upstream"
        } else {
            "current"
        }
    }
}

#[derive(Default)]
pub(super) struct Last {
    success: Option<(RunId, String, Option<String>)>,
    failed: bool,
    definition: Option<Definition>,
}

type History = HashMap<String, Last>;

fn history(
    c: &rusqlite::Connection,
    pid: ProjectId,
    target: &str,
    run: Option<RunId>,
) -> rusqlite::Result<History> {
    let mut runs = c.prepare(
        "SELECT id,command,finished_at,invocation_id FROM runs
        WHERE project_id=?1 AND target=?2 AND source='local' AND finished_at IS NOT NULL
        AND (?3 IS NULL OR id=?3) ORDER BY id DESC",
    )?;
    let mut nodes = c.prepare("SELECT unique_id,status,completed_at FROM node_results WHERE run_id=?1
        AND resource_type IN ('model','snapshot') AND status IN ('success','error','fail','runtime error')")?;
    let mut result = History::new();
    let mut rows = runs.query(rusqlite::params![pid, target, run])?;
    while let Some(row) = rows.next()? {
        if !runner::parse_user_command(row.get_ref(1)?.as_str()?).is_ok_and(|args| eligible(&args))
        {
            continue;
        }
        let rid: RunId = row.get(0)?;
        let mut results = nodes.query([rid])?;
        while let Some(n) = results.next()? {
            let success = n.get_ref(1)?.as_str()? == "success";
            let last = result.entry(n.get(0)?).or_insert_with(|| Last {
                failed: !success,
                ..Last::default()
            });
            if success && last.success.is_none() {
                last.success = Some((
                    rid,
                    n.get::<_, Option<String>>(2)?.unwrap_or(row.get(2)?),
                    row.get(3)?,
                ));
            }
        }
    }
    if run.is_none() {
        let mut saved = c.prepare(
            "SELECT unique_id,run_id,definition FROM built_nodes WHERE project_id=?1 AND target=?2",
        )?;
        let mut rows = saved.query((pid, target))?;
        while let Some(r) = rows.next()? {
            if let Some(last) = result.get_mut(r.get_ref(0)?.as_str()?) {
                if last.success.as_ref().map(|s| s.0) == Some(r.get(1)?) {
                    last.definition = serde_json::from_str(r.get_ref(2)?.as_str()?).ok();
                }
            }
        }
    }
    Ok(result)
}

// A project manifest can belong to another target or predate edits made while
// Loupe was closed. Keep an isolated parse until sources or artifacts change.
pub(super) struct Parsed {
    target: String,
    key: Option<(u128, u64)>,
    dir: Arc<tempfile::TempDir>,
}

impl Core {
    // Reuse a watcher parse without trusting a mutable target file after the dbt
    // lock is released. The next artifact write invalidates this copy.
    pub(super) async fn remember_parse(&self, rt: &ProjectRt, ctx: &Ctx) {
        let Some(target) = ctx.row.target.clone().or_else(|| ctx.default_target()) else {
            return;
        };
        let path = ctx.target_dir(&rt.dir).join("manifest.json");
        let copy = blocking(move || {
            let key = manifest_key(&path)?;
            let dir = Arc::new(tempfile::tempdir().ok()?);
            std::fs::copy(&path, dir.path().join("manifest.json")).ok()?;
            Some(Parsed {
                target,
                key: Some(key),
                dir,
            })
        })
        .await;
        if let Ok(parsed) = copy {
            *rt.comparison.l() = parsed;
        }
    }

    async fn comparison_parse(
        &self,
        rt: &ProjectRt,
        ctx: &Ctx,
        target: &str,
    ) -> R<Arc<tempfile::TempDir>> {
        let path = ctx.target_dir(&rt.dir).join("manifest.json");
        let key = blocking(move || manifest_key(&path)).await?;
        if let Some(parsed) = rt.comparison.l().as_ref() {
            if parsed.target == target && parsed.key == key {
                return Ok(parsed.dir.clone());
            }
        }
        if let Some(problem) = self.dbt_info(&ctx.env, &rt.dir).await.problem {
            return Err(problem);
        }
        let dir = Arc::new(tempfile::tempdir().map_err(|e| e.to_string())?);
        let args = vec![
            "parse".into(),
            "--target-path".into(),
            dir.path().display().to_string(),
            "--log-path".into(),
            dir.path().join("logs").display().to_string(),
        ];
        let (args, _) = runner::final_args(&args, Some(target), None, false);
        if !self.capture(ctx, &rt.dir, &args).await?.success {
            return Err("dbt could not parse the current project".into());
        }
        if rt.watcher.l().is_some() && !rt.parse_dirty.load(Ordering::SeqCst) {
            *rt.comparison.l() = Some(Parsed {
                target: target.into(),
                key,
                dir: dir.clone(),
            });
        }
        Ok(dir)
    }

    // At finish, capture this run. On upgrade, recover matching retained snapshots once.
    pub(super) async fn remember_builds(
        &self,
        pid: ProjectId,
        target: String,
        run: Option<RunId>,
    ) -> R<History> {
        let t = target.clone();
        let mut history = self.store.call(move |c| history(c, pid, &t, run)).await?;
        let cache = self.cache_dir.clone();
        let (history, updates) = blocking(move || {
            let mut missing = HashMap::<_, Vec<_>>::new();
            for (uid, last) in &history {
                if let Some((rid, _, Some(inv))) = &last.success {
                    if last.definition.is_none() {
                        missing
                            .entry((*rid, inv.clone()))
                            .or_default()
                            .push(uid.clone());
                    }
                }
            }
            let mut updates = Vec::new();
            for ((rid, inv), ids) in missing {
                let path = run_state::state_dir(&cache, pid, rid).join("manifest.json");
                let Some(m) = manifest(&path) else { continue };
                if m["metadata"]["invocation_id"].as_str() != Some(&inv) {
                    continue;
                }
                let hashes = plan::signatures(&m);
                for uid in ids {
                    let Some(node) = m["nodes"].get(&uid) else {
                        continue;
                    };
                    let def = Definition::new(node, hashes.get(&uid).copied());
                    if let Ok(json) = serde_json::to_string(&def) {
                        history.get_mut(&uid).unwrap().definition = Some(def);
                        updates.push((uid, rid, json));
                    }
                }
            }
            (history, updates)
        })
        .await?;
        if !updates.is_empty() {
            self.store
                .call(move |c| {
                    let tx = c.transaction()?;
                    for (uid, rid, json) in updates {
                        tx.execute(
                        "INSERT INTO built_nodes (project_id,target,unique_id,run_id,definition)
                         VALUES (?1,?2,?3,?4,?5)
                         ON CONFLICT(project_id,target,unique_id) DO UPDATE SET
                         run_id=excluded.run_id, definition=excluded.definition
                         WHERE excluded.run_id >= built_nodes.run_id",
                        rusqlite::params![pid, target, uid, rid, json],
                    )?;
                    }
                    tx.commit()
                })
                .await?;
        }
        Ok(history)
    }

    pub async fn build_status(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: Option<String>,
    ) -> R<HashMap<String, BuildStatus>> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        let Some(target) = ctx.row.target.clone().or_else(|| ctx.default_target()) else {
            return Ok(HashMap::new());
        };
        let path = ctx.target_dir(&rt.dir).join("manifest.json");
        let history = self.remember_builds(id, target.clone(), None).await?;
        let cache = self.cache_dir.clone();
        let current = if history.values().any(|last| last.definition.is_some()) {
            let guard = rt.dbt_lock.lock().await;
            let parsed = self.comparison_parse(&rt, &ctx, &target).await;
            drop(guard);
            self.clone().drain_parse(rt.clone());
            parsed.ok()
        } else {
            None
        };
        blocking(move || {
            let parsed = current.and_then(|dir| manifest(&dir.path().join("manifest.json")));
            let verified = parsed.is_some();
            let m = parsed
                .or_else(|| manifest(&path))
                .ok_or("Current manifest unavailable")?;
            let hashes = plan::signatures(&m);
            let mut out = HashMap::new();
            let mut evidence = None;
            let mut snapshots = HashMap::new();
            for (uid, node) in m["nodes"].as_object().ok_or("Missing manifest nodes")? {
                if !matches!(node["resource_type"].as_str(), Some("model" | "snapshot"))
                    || node["config"]["materialized"] == "ephemeral"
                    || unique_id.as_ref().is_some_and(|id| id != uid)
                {
                    continue;
                }
                let last = history.get(uid);
                let success = last.and_then(|l| l.success.as_ref());
                let mut status = BuildStatus {
                    state: if success.is_none() {
                        "never"
                    } else {
                        "unavailable"
                    },
                    run_id: success.map(|s| s.0),
                    at: success.map(|s| s.1.clone()),
                    failed: last.is_some_and(|l| l.failed),
                    before: None,
                    after: None,
                    columns: vec![],
                };
                if let Some(old) = last
                    .and_then(|l| l.definition.as_ref())
                    .filter(|_| verified)
                {
                    status.state = old.compare(node, hashes.get(uid).copied());
                    // Older local fingerprints omitted model constraints. Recheck
                    // against the snapshot before reporting a migration as an edit.
                    if matches!(status.state, "upstream" | "modified") {
                        if let Some((run, _, Some(inv))) = success {
                            let old = snapshots.entry(*run).or_insert_with(|| {
                                plan::saved_signatures(&run_state::state_dir(&cache, id, *run), inv)
                            });
                            if let Some(old) = old {
                                let current = evidence.get_or_insert_with(|| plan::evidence(&m));
                                if plan::causes(old, current, &[uid]).is_some_and(|c| c.is_empty())
                                {
                                    status.state = "current";
                                }
                            }
                        }
                    }
                    if unique_id.is_some() {
                        status.before = old.sql.clone();
                        status.after = Definition::new(node, None).sql;
                        let a =
                            serde_json::from_value(serde_json::json!({"columns":old.columns})).ok();
                        let b =
                            serde_json::from_value(serde_json::json!({"columns":node["columns"]}))
                                .ok();
                        status.columns = compute::column_changes(a.as_ref(), b.as_ref());
                    }
                }
                out.insert(uid.clone(), status);
            }
            Ok(out)
        })
        .await?
    }
}

fn manifest(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

impl Core {
    /// Compare the exact two snapshots behind this check, even for failed runs.
    pub async fn build_diff(
        self: &Arc<Self>,
        id: ProjectId,
        run: RunId,
        uid: String,
    ) -> R<Vec<DefinitionDiff>> {
        let rt = self.rt(id).await?;
        let changed = "The build plan changed. Refresh Changes and try again.";
        let timestamp = {
            let mem = rt.changes.l();
            let set = mem
                .state
                .set
                .as_ref()
                .filter(|s| {
                    !mem.state.stale
                        && s.plan
                            .checks
                            .iter()
                            .any(|c| c.run_id == Some(run) && c.causes.contains(&uid))
                })
                .ok_or(changed)?;
            set.manifest_at.clone().ok_or(changed)?
        };
        let invocation: String = self
            .store
            .call(move |c| {
                c.query_row(
            "SELECT invocation_id FROM runs WHERE project_id=?1 AND id=?2 AND source='local'",
            (id,run), |r|r.get(0))
            })
            .await?;
        let old = run_state::state_dir(&self.cache_dir, id, run).join("manifest.json");
        let new = self
            .cache_dir
            .join("ls")
            .join(id.to_string())
            .join("manifest.json");
        blocking(move || -> R<_> {
            let a = manifest(&old)
                .filter(|m| m["metadata"]["invocation_id"] == invocation)
                .ok_or("This run's saved manifest is no longer available.")?;
            let b = manifest(&new)
                .filter(|m| m["metadata"]["generated_at"] == timestamp)
                .ok_or(changed)?;
            Ok(definition_diff(&a, &b, &uid))
        })
        .await?
    }
}

fn definition_diff(a: &Value, b: &Value, uid: &str) -> Vec<DefinitionDiff> {
    fn lookup<'a>(m: &'a Value, uid: &str) -> &'a Value {
        ["nodes", "macros", "sources"]
            .iter()
            .find_map(|k| m[k].get(uid))
            .unwrap_or(&Value::Null)
    }
    let (a, b) = (lookup(a, uid), lookup(b, uid));
    let mut out = vec![];
    let mut add = |field: &str, before: String, after: String| {
        if before != after {
            out.push(DefinitionDiff {
                field: field.into(),
                before,
                after,
            });
        }
    };
    let code = |n: &Value| {
        ["raw_code", "raw_sql", "macro_sql"]
            .iter()
            .find_map(|k| n[k].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    add("Source", code(a), code(b));
    let pretty = |v: &Value| {
        if v.is_null() {
            String::new()
        } else {
            serde_json::to_string_pretty(v).unwrap_or_default()
        }
    };
    for key in [
        "columns",
        "constraints",
        "config",
        "database",
        "schema",
        "alias",
        "identifier",
        "test_metadata",
    ] {
        add(key, pretty(&a[key]), pretty(&b[key]));
    }
    let parents = |n: &Value| {
        let mut ids = n["depends_on"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        ids.join("\n")
    };
    add("Dependencies", parents(a), parents(b));
    if out.is_empty() && a["checksum"] != b["checksum"] {
        out.push(DefinitionDiff {
            field: "Checksum".into(),
            before: pretty(&a["checksum"]),
            after: pretty(&b["checksum"]),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn failures_do_not_replace_success_and_queries_do_not_count() {
        Store::open_in_memory().unwrap().call(|c| {
            let pid = store::insert_project(c,"/synthetic","fixture")?.unwrap();
            for (id,command,target,status) in [
                (1,"build","dev","success"),(2,"run","dev","error"),
                (3,"compile","dev","success"),(4,"build --empty","dev","success"),
                (5,"show --inline 'select 1'","dev","success"),(6,"run","prod","success"),
                (7,"build --profile other","dev","success"),
            ] {
                c.execute("INSERT INTO runs (id,project_id,command,target,status,started_at,finished_at,source)
                    VALUES (?1,?2,?3,?4,?5,'start','end','local')",(id,pid,command,target,status))?;
                c.execute("INSERT INTO node_results (run_id,project_id,unique_id,name,resource_type,status)
                    VALUES (?1,?2,'model.p.a','a','model',?3)",(id,pid,status))?;
            }
            let dev = history(c,pid,"dev",None)?;
            assert!(dev["model.p.a"].failed);
            assert_eq!(dev["model.p.a"].success.as_ref().unwrap().0,1);
            let prod = history(c,pid,"prod",None)?;
            assert!(!prod["model.p.a"].failed);
            assert_eq!(prod["model.p.a"].success.as_ref().unwrap().0,6);
            Ok(())
        }).await.unwrap();
    }

    #[test]
    fn distinguishes_upstream_edits_from_local_renames() {
        let mut m = serde_json::json!({"nodes":{"a":{"raw_code":"select 1"},"b":{"raw_code":"select x as y","depends_on":{"nodes":["a"]}}}});
        let old = Definition::new(&m["nodes"]["b"], Some(plan::signatures(&m)["b"]));
        let state = |m: &Value| old.compare(&m["nodes"]["b"], Some(plan::signatures(m)["b"]));
        assert_eq!(state(&m), "current");
        m["nodes"]["a"]["raw_code"] = "select 2".into();
        assert_eq!(state(&m), "upstream");
        m["nodes"]["b"]["raw_code"] = "select x as z".into();
        assert_eq!(state(&m), "modified");
    }
}
