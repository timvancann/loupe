//! Compare with prod's async glue (compare spec D1 to D8). The pure logic lives in
//! `crate::diff`; this file reads the manifests and the run history, runs the generated SQL with
//! `dbt show`, and stores the results.
//!
//! A compare runs outside the dbt lock, like the SQL workbench (ruling 6): `dbt show` writes only
//! below `<cache>/projects/<id>/show-target/diff`. One compare per project runs at a time (the
//! others queue), so "Compare all" never floods the warehouse, and each one can be cancelled.

use super::{blocking, manifest_key, Core, Ctx, LockExt, ProjectRt, ShowCall, R, SHOW_CANCELLED};
use crate::dbt::runner;
use crate::dbt::show::{self, ShowRows};
use crate::diff::guard::{self, Build};
use crate::diff::key::{self, Key};
use crate::diff::manifest::DiffManifest;
use crate::diff::parse;
use crate::diff::sql::{self, Col, Dialect, Keyed, Relation};
use crate::diff::{SAMPLE_ABOVE, SAMPLE_PCT};
use crate::store::{self, DataDiffRow};
use crate::types::*;
use crate::util::{self, now};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Successful results per node the guards look at.
const BUILDS: u32 = 50;
/// Rows the schema query may return: both sides' columns.
const SCHEMA_ROWS: u32 = 10_000;

/// A parsed manifest with the (mtime, size) it was read at.
type CachedManifest = ((u128, u64), Arc<DiffManifest>);

/// Compare's state in memory (`Core::diff`).
#[derive(Default)]
pub(super) struct DiffMem {
    /// Parsed manifests by path.
    manifests: Mutex<HashMap<PathBuf, CachedManifest>>,
    /// Queued and running compares.
    calls: Mutex<HashMap<(ProjectId, String), Arc<DiffCall>>>,
    /// The last compare per node that stored nothing: dbt's error, or cancelled.
    outcomes: Mutex<HashMap<(ProjectId, String), Outcome>>,
    /// One compare per project at a time.
    locks: Mutex<HashMap<ProjectId, Arc<tokio::sync::Mutex<()>>>>,
}

#[derive(Default)]
struct DiffCall {
    show: Arc<ShowCall>,
    running: AtomicBool,
    /// Wakes the call while it waits for its turn, so a queued compare stops at once.
    cancel: tokio::sync::Notify,
}

impl DiffCall {
    fn stop(&self, core: &Core) {
        core.stop_show(&self.show);
        // a stored permit: a call that is not waiting yet still sees it
        self.cancel.notify_one();
    }
}

#[derive(Clone)]
enum Outcome {
    Error(String),
    Cancelled,
}

/// What every node's compare reads: both manifests and the project's target.
struct Facts {
    dev: Arc<DiffManifest>,
    prod: Option<Arc<DiffManifest>>,
    /// The project's configured target (or the profile's default).
    target: Option<String>,
}

/// One node's facts: its last builds and its file's modification time.
struct NodeFacts {
    builds: Vec<Build>,
    mtime: Option<String>,
}

impl Facts {
    fn input<'a>(&'a self, uid: &str, n: &'a NodeFacts) -> guard::Input<'a> {
        guard::Input {
            adapter: self.dev.metadata.adapter_type.as_deref(),
            dev: self.dev.nodes.get(uid),
            prod: self.prod.as_ref().and_then(|p| p.nodes.get(uid)),
            builds: &n.builds,
            target: self.target.as_deref(),
            file_mtime: n.mtime.as_deref(),
        }
    }
}

/// The production manifest's folder: the defer folder when it holds a manifest.json (D2).
fn prod_folder(ctx: &Ctx) -> Option<PathBuf> {
    ctx.row
        .defer_path
        .as_ref()
        .map(PathBuf::from)
        .filter(|p| p.join("manifest.json").is_file())
}

const NO_PROD: &str = "Compare needs a production manifest: pick the folder that holds it with \
                       defer in the command bar.";

impl Core {
    /// A manifest, parsed once per (mtime, size).
    async fn diff_manifest(&self, path: PathBuf) -> R<Arc<DiffManifest>> {
        let p = path.clone();
        let key = blocking(move || manifest_key(&p))
            .await?
            .ok_or_else(|| format!("There is no manifest at {}.", path.display()))?;
        if let Some((k, m)) = self.diff.manifests.l().get(&path) {
            if *k == key {
                return Ok(m.clone());
            }
        }
        let p = path.clone();
        let m = blocking(move || -> R<DiffManifest> {
            let b = std::fs::read(&p).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
            DiffManifest::from_slice(&b).map_err(|e| format!("Could not read {}: {e}", p.display()))
        })
        .await??;
        let m = Arc::new(m);
        self.diff.manifests.l().insert(path, (key, m.clone()));
        Ok(m)
    }

    async fn diff_facts(&self, rt: &ProjectRt, ctx: &Ctx) -> R<Facts> {
        let dev = self
            .diff_manifest(ctx.target_dir(&rt.dir).join("manifest.json"))
            .await?;
        let prod = match prod_folder(ctx) {
            Some(f) => Some(self.diff_manifest(f.join("manifest.json")).await?),
            None => None,
        };
        let target = ctx
            .row
            .target
            .clone()
            .or(ctx.profile.as_ref().and_then(|p| p.default_target.clone()));
        Ok(Facts { dev, prod, target })
    }

    async fn node_facts(&self, rt: &ProjectRt, facts: &Facts, uid: &str) -> NodeFacts {
        let (pid, u) = (rt.id, uid.to_string());
        let builds = self
            .store
            .call(move |c| store::node_builds(c, pid, &u, BUILDS))
            .await
            .unwrap_or_default();
        let file = facts
            .dev
            .nodes
            .get(uid)
            .and_then(|n| n.original_file_path.as_deref())
            .map(|p| rt.dir.join(p));
        let mtime = match file {
            Some(f) => blocking(move || util::mtime_rfc3339(&f)).await.ok().flatten(),
            None => None,
        };
        NodeFacts { builds, mtime }
    }

    /// Compare's state for the current change set's models: per model whether it can be
    /// compared (D3) and with which key (D4), its stored result and whether that is stale (D7),
    /// and a compare that is queued, running, failed or cancelled.
    pub async fn diff_results(self: &Arc<Self>, id: ProjectId) -> R<DiffResults> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        if prod_folder(&ctx).is_none() {
            return Ok(DiffResults::default());
        }
        let roots: Vec<String> = {
            let m = rt.changes.l();
            m.state
                .set
                .iter()
                .flat_map(|s| s.roots.iter())
                .filter(|r| {
                    matches!(
                        r.change,
                        ChangeKind::Added | ChangeKind::Modified | ChangeKind::Renamed
                    )
                })
                .filter(|r| matches!(r.resource_type.as_str(), "model" | "snapshot"))
                .map(|r| r.unique_id.clone())
                .collect()
        };
        let facts = self.diff_facts(&rt, &ctx).await?;
        let stored: HashMap<String, DataDiffRow> = self
            .store
            .call(move |c| store::data_diffs(c, id))
            .await?
            .into_iter()
            .map(|r| (r.unique_id.clone(), r))
            .collect();
        let mut ignored = self.store.call(move |c| store::diff_ignored(c, id)).await?;
        let mut nodes = Vec::with_capacity(roots.len());
        for uid in roots {
            let nf = self.node_facts(&rt, &facts, &uid).await;
            let checked = guard::check(&facts.input(&uid, &nf));
            let key = key::infer(&facts.dev, &uid);
            let result = stored.get(&uid).and_then(|row| {
                let result: DiffResult = serde_json::from_str(&row.payload_json).ok()?;
                let newest = guard::last_build(&nf.builds, facts.target.as_deref());
                let stale = guard::stale(row.dev_run_id, &row.ran_at, newest, nf.mtime.as_deref());
                let rebuilt = stale.as_deref() == Some(guard::REBUILT);
                Some(StoredDiff {
                    ran_at: row.ran_at.clone(),
                    dev_run_id: row.dev_run_id,
                    prod_generated_at: row.prod_generated_at.clone(),
                    rebuilt_at: newest.filter(|_| rebuilt).and_then(|b| b.completed_at.clone()),
                    stale,
                    result,
                })
            });
            let k = (id, uid.clone());
            let phase = match self.diff.calls.l().get(&k) {
                Some(c) if c.running.load(Ordering::SeqCst) => DiffPhase::Running,
                Some(_) => DiffPhase::Queued,
                None => DiffPhase::Idle,
            };
            let outcome = self.diff.outcomes.l().get(&k).cloned();
            let (blocked, blocked_detail) = match checked {
                Ok(_) => (None, None),
                Err(b) => (Some(b.reason), Some(b.detail)),
            };
            nodes.push(DiffNode {
                unique_id: uid,
                blocked,
                blocked_detail,
                key: key.as_ref().map(|k| k.columns.clone()).unwrap_or_default(),
                key_source: key.map(|k| k.source),
                ignored: ignored.remove(&k.1).unwrap_or_default(),
                phase,
                error: match &outcome {
                    Some(Outcome::Error(e)) => Some(e.clone()),
                    _ => None,
                },
                cancelled: matches!(outcome, Some(Outcome::Cancelled)),
                result,
            });
        }
        Ok(DiffResults {
            prod_configured: true,
            prod_manifest_at: facts.prod.as_ref().and_then(|p| p.metadata.generated_at.clone()),
            nodes,
        })
    }

    /// Compares a model's dev relation with its prod relation and stores the result (D6, D7).
    /// Fails with the guard's reason (D3), dbt's error (nothing stored), or "Query cancelled.".
    /// Waits while another compare of the project runs.
    pub async fn compare_model(self: &Arc<Self>, id: ProjectId, unique_id: String) -> R<StoredDiff> {
        let k = (id, unique_id.clone());
        let call = Arc::new(DiffCall::default());
        if let Some(prev) = self.diff.calls.l().insert(k.clone(), call.clone()) {
            // the same node again: the newer request replaces the older one
            prev.stop(self);
        }
        self.diff.outcomes.l().remove(&k);
        let res = self.compare_inner(id, &unique_id, &call).await;
        // a newer request for the node took over: its outcome is the one to show
        let superseded = {
            let mut calls = self.diff.calls.l();
            match calls.get(&k) {
                Some(c) if Arc::ptr_eq(c, &call) => {
                    calls.remove(&k);
                    false
                }
                Some(_) => true,
                None => false,
            }
        };
        let cancelled = call.show.cancelled.load(Ordering::SeqCst);
        match &res {
            Ok(_) => {
                self.diff.outcomes.l().remove(&k);
            }
            Err(_) if cancelled => {
                if !superseded {
                    self.diff.outcomes.l().insert(k, Outcome::Cancelled);
                }
                return Err(SHOW_CANCELLED.into());
            }
            Err(e) => {
                if !superseded {
                    self.diff.outcomes.l().insert(k, Outcome::Error(e.clone()));
                }
            }
        }
        res
    }

    async fn compare_inner(
        self: &Arc<Self>,
        id: ProjectId,
        uid: &str,
        call: &Arc<DiffCall>,
    ) -> R<StoredDiff> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        if let Some(p) = self.dbt_info(&ctx.env, &rt.dir).await.problem {
            return Err(p);
        }
        if prod_folder(&ctx).is_none() {
            return Err(NO_PROD.into());
        }
        let facts = self.diff_facts(&rt, &ctx).await?;
        let nf = self.node_facts(&rt, &facts, uid).await;
        let build = guard::check(&facts.input(uid, &nf))
            .map_err(|b| format!("{}. {}", b.reason, b.detail))?
            .clone();
        let adapter = facts.dev.metadata.adapter_type.as_deref().unwrap_or("");
        let d = sql::dialect(adapter).ok_or("Compare supports Snowflake and DuckDB only.")?;
        let dev_node = &facts.dev.nodes[uid];
        let dev_rel = Relation::parse(dev_node.relation_name.as_deref().unwrap_or(""))?;
        let prod_rel = match facts
            .prod
            .as_ref()
            .and_then(|p| p.nodes.get(uid))
            .and_then(|n| n.relation_name.as_deref())
        {
            Some(r) => Some(Relation::parse(r)?),
            None => None,
        };
        let key = key::infer(&facts.dev, uid);
        let ignored = self
            .store
            .call(move |c| store::diff_ignored(c, id))
            .await?
            .remove(uid)
            .unwrap_or_default();

        // one compare per project at a time
        let lock = self
            .diff
            .locks
            .l()
            .entry(id)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone();
        // waiting for the turn ends at once when the compare is cancelled
        let _turn = tokio::select! {
            t = lock.lock() => t,
            _ = call.cancel.notified() => return Err(SHOW_CANCELLED.into()),
        };
        if call.show.cancelled.load(Ordering::SeqCst) {
            return Err(SHOW_CANCELLED.into());
        }
        call.running.store(true, Ordering::SeqCst);

        let run = |sql: String, limit: u32| {
            let (me, ctx, rt, show) = (self.clone(), &ctx, &rt, call.show.clone());
            async move { me.diff_show(ctx, rt, &show, &sql, limit).await }
        };
        let result = compare(d, &dev_rel, prod_rel.as_ref(), key.as_ref(), &ignored, &build, run).await?;
        let row = DataDiffRow {
            unique_id: uid.to_string(),
            dev_run_id: Some(build.run_id),
            prod_generated_at: facts
                .prod
                .as_ref()
                .and_then(|p| p.metadata.generated_at.clone()),
            ran_at: now(),
            sample_pct: result.sample_pct,
            payload_json: serde_json::to_string(&result).map_err(|e| e.to_string())?,
        };
        let stored = StoredDiff {
            ran_at: row.ran_at.clone(),
            dev_run_id: row.dev_run_id,
            prod_generated_at: row.prod_generated_at.clone(),
            stale: None,
            rebuilt_at: None,
            result,
        };
        self.store
            .call(move |c| store::put_data_diff(c, id, &row))
            .await?;
        Ok(stored)
    }

    /// One generated query through `dbt show --inline`, outside the dbt lock. Its target and log
    /// folders are Compare's own under the cache.
    async fn diff_show(
        &self,
        ctx: &Ctx,
        rt: &ProjectRt,
        call: &Arc<ShowCall>,
        sql: &str,
        limit: u32,
    ) -> R<ShowRows> {
        sql::jinja_free(sql)?;
        let args: Vec<String> = vec![
            "show".into(),
            "--inline".into(),
            sql.into(),
            "--limit".into(),
            limit.to_string(),
            "--output".into(),
            "json".into(),
        ];
        let (mut args, _) = runner::final_args(&args, ctx.row.target.as_deref(), None, false);
        let base = self.cache_dir.join("projects").join(rt.id.to_string());
        args.extend([
            "--target-path".into(),
            base.join("show-target").join("diff").display().to_string(),
            "--log-path".into(),
            base.join("show-logs").display().to_string(),
        ]);
        if call.cancelled.load(Ordering::SeqCst) {
            return Err(SHOW_CANCELLED.into());
        }
        let res = runner::capture(&ctx.env.dbt_path, &rt.dir, &ctx.env.dotenv, &args, |pid| {
            self.pids.l().insert(pid);
            *call.pid.l() = Some(pid);
            // cancelled between the check and the spawn: stop_show found no pid to signal
            if call.cancelled.load(Ordering::SeqCst) {
                self.signal_show(call, pid);
            }
        })
        .await;
        if let Some(pid) = call.pid.l().take() {
            self.pids.l().remove(&pid);
        }
        if call.cancelled.load(Ordering::SeqCst) {
            return Err(SHOW_CANCELLED.into());
        }
        let cap = res?;
        show::parse_output(&cap.stdout, &cap.stderr)
    }

    /// Stops a node's queued or running compare.
    pub async fn cancel_diff(self: &Arc<Self>, id: ProjectId, unique_id: String) -> R<()> {
        let call = self.diff.calls.l().get(&(id, unique_id)).cloned();
        if let Some(c) = call {
            c.stop(self);
        }
        Ok(())
    }

    /// Sets the columns a model's compares leave out (ruling 27); applies from the next compare.
    pub async fn set_diff_ignored(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
        columns: Vec<String>,
    ) -> R<()> {
        self.store
            .call(move |c| store::set_diff_ignored(c, id, &unique_id, &columns))
            .await
    }

    /// D8: a query for the SQL workbench, built from the node's stored compare. `kind` "column"
    /// lists the keys where `column` differs, dev and prod values side by side; "added" and
    /// "removed" list the rows whose key is only in dev, or only in prod.
    pub async fn diff_drill_sql(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
        kind: String,
        column: Option<String>,
    ) -> R<String> {
        let rows = self.store.call(move |c| store::data_diffs(c, id)).await?;
        let row = rows
            .into_iter()
            .find(|r| r.unique_id == unique_id)
            .ok_or("Compare this model first.")?;
        let r: DiffResult = serde_json::from_str(&row.payload_json)
            .map_err(|e| format!("loupe could not read the stored compare: {e}"))?;
        let what = match (kind.as_str(), column) {
            ("added", _) => DrillWhat::Added,
            ("removed", _) => DrillWhat::Removed,
            ("column", Some(c)) => DrillWhat::Column(c),
            _ => return Err(format!("loupe can't list {kind} rows.")),
        };
        drill(&r, &what)
    }
}

/// What a drill-down asks for, by the dev column name.
#[derive(Debug)]
enum DrillWhat {
    Column(String),
    Added,
    Removed,
}

/// The drill-down SQL from a stored result, each side by its own column names.
fn drill(r: &DiffResult, what: &DrillWhat) -> R<String> {
    let d = sql::dialect(&r.dialect).ok_or("Compare supports Snowflake and DuckDB only.")?;
    let prod = r
        .prod_relation
        .as_deref()
        .filter(|_| r.in_prod)
        .ok_or("Not found in prod.")?;
    if r.key.is_empty() || r.key.len() != r.key_prod.len() {
        return Err("This compare did not match rows by key, so they can't be listed.".into());
    }
    let key: Vec<Col> = r
        .key
        .iter()
        .zip(&r.key_prod)
        .map(|(dev, prod)| Col {
            dev: dev.clone(),
            prod: prod.clone(),
        })
        .collect();
    let what = match what {
        DrillWhat::Added => sql::Drill::Added,
        DrillWhat::Removed => sql::Drill::Removed,
        DrillWhat::Column(column) => {
            let c = r
                .columns
                .iter()
                .find(|c| c.name == *column && c.mismatches.is_some())
                .ok_or_else(|| format!("{column} was not compared value by value."))?;
            sql::Drill::Column(Col {
                dev: c.name.clone(),
                prod: c.prod_name.clone(),
            })
        }
    };
    let sql = sql::drill_sql(d, &r.dev_relation, prod, &key, &what);
    sql::jinja_free(&sql)?;
    Ok(sql)
}

/// The compare itself (D5, D6, ruling 27): the schema query, then the keyed, keyless or
/// dev-only query. With duplicate keys the keyed counts are withheld and a keyless query
/// follows. `ignored` columns (the user's names) are left out. `run` sends one query and
/// returns its rows.
async fn compare<F, Fut>(
    d: &dyn Dialect,
    dev: &Relation,
    prod: Option<&Relation>,
    key: Option<&Key>,
    ignored: &[String],
    build: &Build,
    run: F,
) -> R<DiffResult>
where
    F: Fn(String, u32) -> Fut,
    Fut: std::future::Future<Output = R<ShowRows>>,
{
    let dev_r = dev.render(d);
    let prod_r = prod.map(|p| p.render(d));
    let schema = parse::schema(&run(d.schema_sql(dev, prod), SCHEMA_ROWS).await?)?;
    if schema.dev.is_empty() {
        return Err(format!(
            "{dev_r} was not found in the warehouse (missing, or not visible to your role). \
             Build the model again, then compare."
        ));
    }
    let mut out = DiffResult {
        dialect: d.name().into(),
        dev_relation: dev_r.clone(),
        prod_relation: prod_r.clone(),
        in_prod: false,
        dev_rows: 0,
        prod_rows: None,
        key: vec![],
        key_prod: vec![],
        key_source: None,
        key_note: None,
        sample_pct: None,
        dev_null_keys: None,
        prod_null_keys: None,
        dev_duplicate_keys: None,
        prod_duplicate_keys: None,
        ignored: vec![],
        approx_distinct: false,
        columns_added: vec![],
        columns_removed: vec![],
        columns_retyped: vec![],
        added: None,
        removed: None,
        changed: None,
        matched: None,
        columns: vec![],
        dev_built_at: build.completed_at.clone(),
    };
    let Some(prod_r) = prod_r.filter(|_| !schema.prod.is_empty()) else {
        // not in prod yet: the dev row count only
        out.dev_rows = parse::dev_count(&run(sql::count_sql(d, &dev_r), 1).await?)?;
        return Ok(out);
    };
    out.in_prod = true;
    let sd = parse::schema_diff(d, &schema);
    out.columns_added = sd.added.clone();
    out.columns_removed = sd.removed.clone();
    out.columns_retyped = sd.retyped.clone();
    let big = schema.prod_rows.is_some_and(|n| n >= SAMPLE_ABOVE);
    let resolved = key.map(|k| parse::resolve_key(&k.columns, &sd, &schema));
    let ignored_dev = parse::ignored_dev_names(ignored, &sd);
    let is_ignored = |c: &Col| ignored_dev.contains(&c.dev);
    match resolved {
        Some(Ok(key_cols)) => {
            let is_key = |c: &Col| key_cols.iter().any(|k| k.dev == c.dev);
            let compare: Vec<Col> = sd
                .shared
                .iter()
                .zip(&sd.same_type)
                .filter(|(c, same)| **same && !is_key(c) && !is_ignored(c))
                .map(|(c, _)| c.clone())
                .collect();
            let sample_pct = big.then_some(SAMPLE_PCT);
            let sql = sql::keyed_sql(
                d,
                &Keyed {
                    dev: &dev_r,
                    prod: &prod_r,
                    key: &key_cols,
                    compare: &compare,
                    sample_pct,
                },
            );
            let k = parse::keyed(&run(sql, 1).await?, &compare)?;
            out.dev_null_keys = Some(k.dev_null_keys);
            out.prod_null_keys = Some(k.prod_null_keys);
            out.dev_duplicate_keys = Some(k.dev_duplicate_keys);
            out.prod_duplicate_keys = Some(k.prod_duplicate_keys);
            let key_names: Vec<&str> = key_cols.iter().map(|c| c.dev.as_str()).collect();
            if k.dev_duplicate_keys + k.prod_duplicate_keys == 0 {
                out.dev_rows = k.dev_rows;
                out.prod_rows = Some(k.prod_rows);
                out.key = key_cols.iter().map(|c| c.dev.clone()).collect();
                out.key_prod = key_cols.iter().map(|c| c.prod.clone()).collect();
                out.key_source = key.map(|k| k.source);
                out.sample_pct = sample_pct;
                out.added = Some(k.added);
                out.removed = Some(k.removed);
                out.changed = Some(k.changed);
                out.matched = Some(k.matched);
                out.ignored = ignored_dev.iter().filter(|n| !key_names.contains(&n.as_str())).cloned().collect();
                out.columns = sd
                    .shared
                    .iter()
                    .filter(|c| !is_key(c) && !is_ignored(c))
                    .map(|c| DiffColumn {
                        name: c.dev.clone(),
                        prod_name: c.prod.clone(),
                        mismatches: compare
                            .iter()
                            .position(|x| x.dev == c.dev)
                            .map(|i| k.mismatches[i]),
                        ..Default::default()
                    })
                    .collect();
                return Ok(out);
            }
            out.key_note = Some(format!(
                "Duplicate keys: {} in dev and {} in prod{}, so {} is not unique and rows can't \
                 be matched one to one. Counts, nulls and distinct values only.",
                k.dev_duplicate_keys,
                k.prod_duplicate_keys,
                if sample_pct.is_some() { " (in the sample)" } else { "" },
                key_names.join(", ")
            ));
        }
        Some(Err(note)) => out.key_note = Some(note),
        None => {}
    }
    // no key, a key column missing on one side, or duplicate keys
    let cols: Vec<Col> = sd.shared.iter().filter(|c| !is_ignored(c)).cloned().collect();
    let sql = sql::profile_sql(d, &dev_r, &prod_r, &cols, big);
    let (dev_rows, prod_rows, columns) = parse::profile(&run(sql, 1).await?, &cols)?;
    out.dev_rows = dev_rows;
    out.prod_rows = Some(prod_rows);
    out.approx_distinct = big;
    out.columns = columns;
    out.ignored = ignored_dev;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::sql::DuckDb;
    use serde_json::{json, Value};
    use std::sync::Mutex as StdMutex;

    fn rows(cols: &[&str], r: Vec<Vec<Value>>) -> ShowRows {
        ShowRows {
            columns: cols.iter().map(|c| c.to_string()).collect(),
            rows: r,
        }
    }

    const SCHEMA: [&str; 7] = ["side", "name", "type", "precision", "scale", "pos", "rows"];

    fn col(side: &str, name: &str, ty: &str, pos: i64) -> Vec<Value> {
        vec![json!(side), json!(name), json!(ty), Value::Null, Value::Null, json!(pos), Value::Null]
    }

    fn build() -> Build {
        Build {
            run_id: 3,
            completed_at: Some("2026-12-13T10:00:00Z".into()),
            command: "build".into(),
            target: Some("dev".into()),
            started_at: Some("2026-12-13T09:59:00Z".into()),
        }
    }

    const KEYED: [&str; 10] = [
        "dev_rows", "prod_rows", "dev_null_keys", "prod_null_keys", "dev_duplicate_keys",
        "prod_duplicate_keys", "added", "removed", "matched", "changed",
    ];

    /// The keyed query's answer: the counts in KEYED order, then m0, m1, ...
    fn keyed_rows(counts: [i64; 10], mismatches: &[i64]) -> ShowRows {
        let mut cols: Vec<String> = KEYED.iter().map(|c| c.to_string()).collect();
        cols.extend((0..mismatches.len()).map(|i| format!("m{i}")));
        let row = counts.iter().chain(mismatches).map(|n| json!(n)).collect();
        ShowRows { columns: cols, rows: vec![row] }
    }

    /// Answers the queries in order and records them.
    struct Fake {
        answers: StdMutex<Vec<R<ShowRows>>>,
        sent: StdMutex<Vec<String>>,
    }

    impl Fake {
        fn new(answers: Vec<R<ShowRows>>) -> Self {
            Fake {
                answers: StdMutex::new(answers),
                sent: StdMutex::new(vec![]),
            }
        }
        async fn run(&self, sql: String) -> R<ShowRows> {
            self.sent.lock().unwrap().push(sql);
            self.answers.lock().unwrap().remove(0)
        }
    }

    fn rel(s: &str) -> Relation {
        Relation::parse(s).unwrap()
    }

    #[tokio::test]
    async fn keyed_compare_reports_the_seeded_change() {
        let mut schema = vec![
            col("dev", "order_id", "INTEGER", 1),
            col("dev", "status", "VARCHAR", 2),
            col("dev", "revenue", "HUGEINT", 3),
            col("dev", "extra", "INTEGER", 4),
            col("prod", "order_id", "INTEGER", 1),
            col("prod", "status", "VARCHAR", 2),
            col("prod", "revenue", "BIGINT", 3),
        ];
        schema.push(vec![json!("prod_rows"), Value::Null, Value::Null, Value::Null, Value::Null, Value::Null, json!(3)]);
        let fake = Fake::new(vec![
            Ok(rows(&SCHEMA, schema)),
            Ok(keyed_rows([4, 3, 1, 0, 0, 0, 1, 0, 3, 1], &[1])),
        ]);
        let key = Key {
            columns: vec!["order_id".into()],
            source: KeySource::UniqueKey,
        };
        let r = compare(
            &DuckDb,
            &rel(r#""f"."main"."orders""#),
            Some(&rel(r#""f"."prod"."orders""#)),
            Some(&key),
            &[],
            &build(),
            |sql, _| fake.run(sql),
        )
        .await
        .unwrap();
        let sent = fake.sent.lock().unwrap().clone();
        assert!(sent[0].contains("information_schema.columns"));
        // revenue is retyped, so only status is compared value by value; no sampling below 10M
        assert!(sent[1].contains(r#"case when d."status" is distinct from p."status""#));
        assert!(!sent[1].contains("d.\"revenue\" is distinct"));
        assert!(!sent[1].contains("where mod"));
        assert_eq!((r.dev_rows, r.prod_rows), (4, Some(3)));
        assert_eq!((r.added, r.removed, r.changed, r.matched), (Some(1), Some(0), Some(1), Some(3)));
        assert_eq!(r.key, vec!["order_id"]);
        assert_eq!(r.key_source, Some(KeySource::UniqueKey));
        assert_eq!(r.columns_added.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["extra"]);
        assert!(r.columns_removed.is_empty());
        assert_eq!(r.columns_retyped[0].name, "revenue");
        let mm: Vec<(&str, Option<u64>)> = r.columns.iter().map(|c| (c.name.as_str(), c.mismatches)).collect();
        assert_eq!(mm, vec![("status", Some(1)), ("revenue", None)]);
        assert_eq!(r.sample_pct, None);
        assert!(r.in_prod);
        assert_eq!(r.dev_built_at.as_deref(), Some("2026-12-13T10:00:00Z"));
        // a NULL-key dev row is counted apart, not as added and removed
        assert_eq!((r.dev_null_keys, r.prod_null_keys), (Some(1), Some(0)));
        assert!(sent[1].contains(r#"where not ("order_id" is null)"#), "{}", sent[1]);

        // drill-down from the stored result
        let col = |c: &str| DrillWhat::Column(c.into());
        let sql = drill(&r, &col("status")).unwrap();
        assert!(sql.contains(r#"where d."status" is distinct from p."status""#), "{sql}");
        assert!(!sql.contains("limit"), "the workbench's limit applies: {sql}");
        assert!(drill(&r, &col("revenue")).unwrap_err().contains("not compared value by value"));
        assert!(drill(&r, &DrillWhat::Added).unwrap().contains("not exists"));
    }

    #[tokio::test]
    async fn each_side_by_its_own_names_and_ignored_columns_left_out() {
        let mut schema = vec![
            col("dev", "ID", "INTEGER", 1),
            col("dev", "Status", "VARCHAR", 2),
            col("dev", "LOADED_AT", "TIMESTAMP", 3),
            col("prod", "id", "INTEGER", 1),
            col("prod", "STATUS", "VARCHAR", 2),
            col("prod", "loaded_at", "TIMESTAMP", 3),
        ];
        schema.push(vec![json!("prod_rows"), Value::Null, Value::Null, Value::Null, Value::Null, Value::Null, json!(3)]);
        let fake = Fake::new(vec![Ok(rows(&SCHEMA, schema)), Ok(keyed_rows([3, 3, 0, 0, 0, 0, 0, 0, 3, 1], &[1]))]);
        let key = Key { columns: vec!["id".into()], source: KeySource::Tests };
        let (dev, prod) = (rel("db.dev.t"), rel("db.prod.t"));
        let r = compare(&DuckDb, &dev, Some(&prod), Some(&key), &["loaded_at".into()], &build(), |s, _| fake.run(s))
            .await
            .unwrap();
        let sent = fake.sent.lock().unwrap().clone();
        assert!(!sent[1].contains("LOADED_AT") && !sent[1].contains("loaded_at"), "{}", sent[1]);
        assert_eq!(r.ignored, ["LOADED_AT"]);
        assert_eq!((r.key.clone(), r.key_prod.clone()), (vec!["ID".to_string()], vec!["id".to_string()]));
        assert_eq!(r.columns.len(), 1);
        assert_eq!((r.columns[0].name.as_str(), r.columns[0].prod_name.as_str()), ("Status", "STATUS"));
        let sql = drill(&r, &DrillWhat::Column("Status".into())).unwrap();
        assert!(sql.contains(r#"join db.prod.t p on d."ID" = p."id""#), "{sql}");
        assert!(sql.contains(r#"where d."Status" is distinct from p."STATUS""#), "{sql}");
    }

    #[tokio::test]
    async fn duplicate_keys_withhold_the_keyed_counts() {
        let schema = || {
            let mut s = vec![col("dev", "id", "INTEGER", 1), col("dev", "a", "VARCHAR", 2)];
            s.push(col("prod", "id", "INTEGER", 1));
            s.push(col("prod", "a", "VARCHAR", 2));
            rows(&SCHEMA, s)
        };
        let profile = rows(
            &["dev_rows", "prod_rows", "dev_nulls_0", "prod_nulls_0", "dev_distinct_0", "prod_distinct_0", "dev_nulls_1", "prod_nulls_1", "dev_distinct_1", "prod_distinct_1"],
            vec![vec![json!(5), json!(4), json!(0), json!(0), json!(4), json!(4), json!(0), json!(0), json!(2), json!(2)]],
        );
        let fake = Fake::new(vec![Ok(schema()), Ok(keyed_rows([5, 4, 0, 0, 1, 0, 1, 0, 4, 0], &[0])), Ok(profile)]);
        let key = Key { columns: vec!["id".into()], source: KeySource::PrimaryKey };
        let (dev, prod) = (rel("db.dev.t"), rel("db.prod.t"));
        let r = compare(&DuckDb, &dev, Some(&prod), Some(&key), &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap();
        assert!(fake.sent.lock().unwrap()[2].contains("count(distinct \"a\")"));
        assert_eq!(r.dev_duplicate_keys, Some(1));
        assert!(r.key.is_empty());
        assert_eq!((r.added, r.changed, r.matched), (None, None, None));
        assert!(r.key_note.as_deref().unwrap().starts_with("Duplicate keys: 1 in dev and 0 in prod, so id is not unique"));
        assert_eq!(r.columns[0].dev_distinct, Some(4));
        assert!(drill(&r, &DrillWhat::Added).is_err());
    }

    #[tokio::test]
    async fn large_tables_are_sampled_and_missing_keys_fall_back() {
        let big = || {
            let mut s = vec![col("dev", "id", "INTEGER", 1), col("dev", "a", "VARCHAR", 2)];
            s.push(col("prod", "id", "INTEGER", 1));
            s.push(col("prod", "a", "VARCHAR", 2));
            s.push(vec![json!("prod_rows"), Value::Null, Value::Null, Value::Null, Value::Null, Value::Null, json!(25_000_000)]);
            rows(&SCHEMA, s)
        };
        let keyed = keyed_rows([25_000_100, 25_000_000, 0, 0, 0, 0, 12, 2, 2_500_000, 311], &[311]);
        let fake = Fake::new(vec![Ok(big()), Ok(keyed)]);
        let key = Key { columns: vec!["id".into()], source: KeySource::Tests };
        let (dev, prod) = (rel("db.dev.t"), rel("db.prod.t"));
        let r = compare(&DuckDb, &dev, Some(&prod), Some(&key), &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap();
        assert!(fake.sent.lock().unwrap()[1].contains("and mod(abs(hash(cast(\"id\" as varchar))), 100) < 10"));
        // the keyed counts are the sample's, marked as such; the row counts are full (ruling 27)
        assert_eq!(r.sample_pct, Some(10));
        assert_eq!((r.added, r.changed, r.matched), (Some(12), Some(311), Some(2_500_000)));
        assert_eq!((r.dev_rows, r.prod_rows), (25_000_100, Some(25_000_000)));

        // a key column prod lacks: counts, nulls and distinct values, approximate when large
        let profile = rows(
            &["dev_rows", "prod_rows", "dev_nulls_0", "prod_nulls_0", "dev_distinct_0", "prod_distinct_0", "dev_nulls_1", "prod_nulls_1", "dev_distinct_1", "prod_distinct_1"],
            vec![vec![json!(5), json!(5), json!(0), json!(0), json!(5), json!(5), json!(1), json!(2), json!(3), json!(3)]],
        );
        let fake = Fake::new(vec![Ok(big()), Ok(profile)]);
        let key = Key { columns: vec!["nope".into()], source: KeySource::PrimaryKey };
        let r = compare(&DuckDb, &dev, Some(&prod), Some(&key), &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap();
        assert!(fake.sent.lock().unwrap()[1].contains("approx_count_distinct(\"a\")"));
        assert!(r.key.is_empty());
        assert!(r.key_note.as_deref().unwrap().contains("nope is not in dev"));
        assert!(r.approx_distinct);
        assert_eq!(r.columns[1].prod_nulls, Some(2));
        assert_eq!(r.added, None);
        assert!(drill(&r, &DrillWhat::Column("a".into())).unwrap_err().contains("did not match rows by key"));
    }

    #[tokio::test]
    async fn not_in_prod_yet_and_errors() {
        // no prod table: the dev row count only
        let fake = Fake::new(vec![
            Ok(rows(&SCHEMA, vec![col("dev", "id", "INTEGER", 1)])),
            Ok(rows(&["dev_rows"], vec![vec![json!(42)]])),
        ]);
        let (dev, prod) = (rel("db.dev.t"), rel("db.prod.t"));
        let r = compare(&DuckDb, &dev, Some(&prod), None, &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap();
        assert!(!r.in_prod);
        assert_eq!((r.dev_rows, r.prod_rows), (42, None));
        assert!(fake.sent.lock().unwrap()[1].starts_with("select count(*)"));
        // no prod manifest entry at all: the schema query asks for dev only
        let fake = Fake::new(vec![
            Ok(rows(&SCHEMA, vec![col("dev", "id", "INTEGER", 1)])),
            Ok(rows(&["dev_rows"], vec![vec![json!(1)]])),
        ]);
        compare(&DuckDb, &dev, None, None, &[], &build(), |s, _| fake.run(s)).await.unwrap();
        assert!(!fake.sent.lock().unwrap()[0].contains("prod"));

        // the dev table is gone; dbt's error passes through
        let fake = Fake::new(vec![Ok(rows(&SCHEMA, vec![]))]);
        let e = compare(&DuckDb, &dev, Some(&prod), None, &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap_err();
        assert!(e.contains("db.dev.t was not found in the warehouse (missing, or not visible to your role)"), "{e}");
        let fake = Fake::new(vec![Err("Catalog Error: boom".into())]);
        let e = compare(&DuckDb, &dev, Some(&prod), None, &[], &build(), |s, _| fake.run(s))
            .await
            .unwrap_err();
        assert_eq!(e, "Catalog Error: boom");
    }
}
