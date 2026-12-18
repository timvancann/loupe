//! The Changes page's async glue (plan Task 6, changes spec §1). The pure logic lives in
//! `crate::changes`; this file wires it to the store, the dbt lock, `capture` and the events.
//!
//! Recompute only while someone is looking (ruling 9): `get_changes` returns the state at once
//! and schedules a computation; a manifest reload only marks the set stale. Computations are
//! debounced and single flight through `changes_gen` and `changes_lock` (the `score_gen`
//! pattern). The base parse and both `dbt ls` calls run under the project's dbt lock and write
//! only below the app cache dir.

use super::{blocking, manifest_key, Core, Ctx, LockExt, ProjectRt, R};
use crate::changes::base;
use crate::changes::compute::{self, LsKind, SlimManifest};
use crate::changes::git::{self, GitError, ProcessGit, RepoInfo};
use crate::changes::{my_dev, plan};
use crate::dbt::log::parse_line;
use crate::dbt::runner::{self, DeferMode};
use crate::project::profiles;
use crate::store;
use crate::types::*;
use crate::util::{self, now};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// After a save the page asks again at once; wait this long so a burst of saves computes once.
const STALE_DEBOUNCE: Duration = Duration::from_secs(2);
/// Lines of dbt output kept for the error details.
const OUTPUT_TAIL: usize = 60;

/// A project's change set in memory (ruling 9). Lives in `ProjectRt::changes`.
#[derive(Debug, Default)]
pub(super) struct ChangesMem {
    /// What `get_changes` returns at once and what `changes-updated` carries.
    pub state: ChangesState,
    /// The base the set was computed against, e.g. `branch:<sha>` or `production:<mtime>`;
    /// a different key means recompute.
    pub base_key: Option<String>,
    /// `manifest_key()` (mtime, size) of the manifest the set was computed from.
    pub manifest: Option<(u128, u64)>,
    /// Build selectors of the set's buildable roots (D6).
    pub selectors: Vec<String>,
    /// The next computation ignores the cached key (Refresh).
    pub force: bool,
}

/// Why a computation stopped, written for the user.
struct Fail {
    kind: ChangesErrorKind,
    message: String,
    output: Option<String>,
}

impl Fail {
    fn new(kind: ChangesErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            output: None,
        }
    }
}

impl From<GitError> for Fail {
    fn from(e: GitError) -> Self {
        let output = matches!(e, GitError::Failed(_)).then(|| e.message());
        Fail {
            kind: e.kind(),
            message: match &e {
                GitError::Failed(_) => "A git command failed.".into(),
                _ => e.message(),
            },
            output,
        }
    }
}

/// The base resolved cheaply (git calls and a stat), before any dbt work.
struct Resolved {
    kind: ChangeBaseKind,
    key: String,
    repo: Option<RepoInfo>,
    sha: Option<String>,
    default_branch: Option<String>,
    /// The `--state` folder: Production's defer folder, or My dev's snapshot folder.
    prod: Option<PathBuf>,
    /// My dev: when the snapshot was last updated and by which run (None when the store lost
    /// it), and that run's command while it is still stored.
    snapshot: Option<(store::MyDevSnapshot, Option<String>)>,
}

fn prod_folder(ctx: &Ctx) -> Option<PathBuf> {
    ctx.row
        .defer_path
        .as_ref()
        .map(PathBuf::from)
        .filter(|p| p.join("manifest.json").is_file())
}

fn age_secs(path: &Path) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    std::time::SystemTime::now()
        .duration_since(t)
        .ok()
        .map(|d| d.as_secs())
}

/// dbt's error events and stderr, for the error details.
fn dbt_output(cap: &runner::Captured) -> String {
    let mut lines: Vec<String> = cap
        .stdout
        .iter()
        .map(|l| parse_line(l))
        .filter(|l| matches!(l.level.as_str(), "error" | "warn"))
        .map(|l| util::clean_dbt_msg(&l.msg))
        .filter(|m| !m.is_empty())
        .collect();
    lines.extend(cap.stderr.iter().cloned());
    let skip = lines.len().saturating_sub(OUTPUT_TAIL);
    lines[skip..].join("\n")
}

fn looks_offline(output: &str) -> bool {
    let o = output.to_lowercase();
    [
        "network",
        "connect",
        "resolve host",
        "dns",
        "timed out",
        "hub.getdbt.com",
        "failed to download",
    ]
    .iter()
    .any(|w| o.contains(w))
}

impl Core {
    fn emit_changes(&self, rt: &ProjectRt) {
        let state = rt.changes.l().state.clone();
        self.sink.changes_updated(&ChangesUpdated {
            project_id: rt.id,
            state,
        });
    }

    async fn stored_kind(&self, id: ProjectId) -> ChangeBaseKind {
        self.store
            .call(move |c| store::get_change_base(c, id))
            .await
            .ok()
            .flatten()
            .and_then(|s| ChangeBaseKind::parse(&s))
            .unwrap_or_default()
    }

    /// Git bases need a repository with commits; Production needs a defer folder with a
    /// manifest.json. My dev is always offered: without a snapshot it says how to get one (D9).
    async fn available_kinds(&self, rt: &ProjectRt, ctx: &Ctx) -> Vec<ChangeBaseKind> {
        let mut out = Vec::new();
        if git::repo_info(&ProcessGit, &rt.dir).await.is_ok() {
            out.push(ChangeBaseKind::Uncommitted);
            out.push(ChangeBaseKind::Branch);
        }
        let ctx_row = ctx.row.defer_path.clone();
        let prod = blocking(move || {
            ctx_row
                .map(PathBuf::from)
                .is_some_and(|p| p.join("manifest.json").is_file())
        })
        .await
        .unwrap_or(false);
        if prod {
            out.push(ChangeBaseKind::Production);
        }
        out.push(ChangeBaseKind::MyDev);
        out
    }

    /// Spec D9: merges the nodes a local `build` or `run` built (`results` with status success,
    /// whatever the run's own status) into the My dev snapshot. The caller has checked the verb,
    /// `--empty`, the target and that run_results.json is this run's (`invocation_id`); the
    /// manifest is checked here. The merged file is prepared first, then the row is written and
    /// the file moved into place in one transaction, so file and row never disagree. A failure
    /// costs only this update, never the run.
    pub(super) async fn keep_my_dev(
        &self,
        rt: &ProjectRt,
        run_id: RunId,
        target: PathBuf,
        invocation_id: String,
        results: &[NodeResult],
    ) {
        // the project was removed while this run finished: its cache is gone, keep it so
        if !self.projects.l().contains_key(&rt.id) {
            return;
        }
        let built: std::collections::HashSet<String> = results
            .iter()
            .filter(|r| r.status == "success")
            .map(|r| r.unique_id.clone())
            .collect();
        let (cache, pid) = (self.cache_dir.clone(), rt.id);
        let dest = my_dev::dir(&cache, pid);
        let d = dest.clone();
        let prepared = blocking(move || my_dev::prepare(&target, &d, &built, &invocation_id)).await;
        let tmp = match prepared.and_then(|r| r.map_err(|e| e.to_string())) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("loupe: run {run_id} did not update the My dev base: {e}");
                return;
            }
        };
        let snap = store::MyDevSnapshot {
            taken_at: now(),
            run_id,
        };
        let t = tmp.clone();
        let written = self
            .store
            .call(move |c| {
                let tx = c.transaction()?;
                store::set_my_dev_snapshot(&tx, pid, &snap)?;
                my_dev::commit(&t, &dest)
                    // carries the io error out; the transaction rolls back on drop
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                tx.commit()
            })
            .await;
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            eprintln!("loupe: run {run_id} did not update the My dev base: {e}");
            return;
        }
        // a set computed against My dev now has an older base
        if rt.changes.l().state.kind == ChangeBaseKind::MyDev {
            self.mark_changes_stale(rt);
        }
    }

    /// The current ChangesState at once; computes in a spawned task when `refresh` is set or the
    /// cached set is missing or stale, emitting `changes-updated` as it goes (waiting, computing,
    /// ready or error). Plan Task 6, rulings 9 and 17.
    pub async fn get_changes(self: &Arc<Self>, id: ProjectId, refresh: bool) -> R<ChangesState> {
        let rt = self.rt(id).await?;
        let kind = self.stored_kind(id).await;
        let ctx = self.ctx(&rt).await?;
        let available = self.available_kinds(&rt, &ctx).await;
        let (state, delay) = {
            let mut m = rt.changes.l();
            m.state.kind = kind;
            m.state.available_kinds = available;
            if refresh {
                m.force = true;
            }
            let delay = if m.state.stale && !refresh {
                STALE_DEBOUNCE
            } else {
                Duration::ZERO
            };
            (m.state.clone(), delay)
        };
        self.schedule_changes(&rt, delay);
        Ok(state)
    }

    /// Stores the base kind (`store::set_change_base`) and recomputes. Plan Task 6.
    pub async fn set_change_base(self: &Arc<Self>, id: ProjectId, kind: ChangeBaseKind) -> R<()> {
        let rt = self.rt(id).await?;
        self.store
            .call(move |c| store::set_change_base(c, id, Some(kind.as_str())))
            .await?;
        {
            let mut m = rt.changes.l();
            m.state.kind = kind;
            m.state.state = ChangesPhase::Computing;
            m.state.error = None;
            m.state.error_kind = None;
            m.state.dbt_output = None;
        }
        self.emit_changes(&rt);
        self.schedule_changes(&rt, Duration::ZERO);
        Ok(())
    }

    /// The diff of one file of the current change set against its git base. Only a path the set
    /// lists is read, so the page cannot ask for any other file.
    pub async fn get_file_diff(self: &Arc<Self>, id: ProjectId, path: String) -> R<FileDiff> {
        let rt = self.rt(id).await?;
        let (file, sha) = {
            let m = rt.changes.l();
            let Some(set) = &m.state.set else {
                return Err("The changes have not been computed yet.".into());
            };
            let Some(sha) = set.base.sha.clone() else {
                return Err("Diffs need a git base: pick Uncommitted or Branch.".into());
            };
            let Some(f) = set.files.iter().find(|f| f.path == path).cloned() else {
                return Err(format!("{path} is not in the change set."));
            };
            (f, sha)
        };
        let untracked = if file.status == FileStatus::Untracked {
            let p = rt.dir.join(&file.path);
            let bytes = blocking(move || std::fs::read(p).unwrap_or_default())
                .await
                .unwrap_or_default();
            if bytes.contains(&0) {
                return Ok(FileDiff {
                    file,
                    base: sha.chars().take(7).collect(),
                    text: String::new(),
                    binary: true,
                    truncated: false,
                });
            }
            Some(String::from_utf8_lossy(&bytes).into_owned())
        } else {
            None
        };
        let text = git::file_diff(&ProcessGit, &rt.dir, &sha, &file, untracked.as_deref())
            .await
            .map_err(|e| e.message())?;
        let binary = text.lines().any(|l| l.starts_with("Binary files "));
        let (text, truncated) = git::cap_lines(text, git::DIFF_CAP);
        Ok(FileDiff {
            file,
            base: sha.chars().take(7).collect(),
            text,
            binary,
            truncated,
        })
    }

    /// `defer`: the page's "with defer" checkbox. None (the palette) follows the project's defer
    /// toggle (ruling 23). Either way it defers only when a production manifest is set.
    /// One Changes build at a time per project, including time spent queued.
    pub async fn build_changes(
        self: &Arc<Self>,
        id: ProjectId,
        which: BuildWhich,
        defer: Option<bool>,
    ) -> R<RunId> {
        let rt = self.rt(id).await?;
        // Serialize only Changes submissions. Other commands can still queue normally.
        let _start = rt
            .changes_start
            .try_lock()
            .map_err(|_| "A Changes build is already starting.".to_string())?;
        if let Some(run) = self
            .runs
            .l()
            .values()
            .find(|h| h.project_id == id && h.live.l().summary.change_build.is_some())
        {
            return Err(format!(
                "Changes build #{} is already queued or running.",
                run.id
            ));
        }
        let ctx = self.ctx(&rt).await?;
        let target = ctx.row.target.clone().or_else(|| ctx.default_target());
        let selectors = {
            let m = rt.changes.l();
            match (&m.state.set, m.state.state, m.state.stale) {
                (Some(set), ChangesPhase::Ready, false) if set.plan.target != target => {
                    return Err("The target changed. Refresh Changes before building.".into());
                }
                (Some(set), ChangesPhase::Ready, false) if which == BuildWhich::Outstanding => {
                    set.plan.selectors.clone()
                }
                (Some(_), ChangesPhase::Ready, false) => m.selectors.clone(),
                _ => {
                    return Err(
                        "The change set is not ready yet. Wait until it has been computed.".into(),
                    )
                }
            }
        };
        if selectors.is_empty() {
            return Err("Nothing to build: none of the changed nodes can be built.".into());
        }
        let defer = if defer.unwrap_or(ctx.row.defer_enabled) {
            prod_folder(&ctx)
        } else {
            None
        };
        let impacted = which == BuildWhich::Impacted;
        let args = compute::build_args(&selectors, impacted, None);
        let display = compute::build_command(&selectors, impacted, defer.as_deref());
        let mode = match defer {
            Some(d) => DeferMode::On(d),
            None => DeferMode::Off,
        };
        self.start_run_kind(id, args, display, mode, None, Some(which))
            .await
    }

    /// After a manifest reload: a set in memory is marked stale (the page, if open, asks again).
    pub(super) fn mark_changes_stale(&self, rt: &ProjectRt) {
        let changed = {
            let mut m = rt.changes.l();
            if m.state.set.is_some() && !m.state.stale {
                m.state.stale = true;
                true
            } else {
                false
            }
        };
        if changed {
            self.emit_changes(rt);
        }
    }

    /// Debounced, single-flight computation: the newest request runs, older ones drop out.
    fn schedule_changes(self: &Arc<Self>, rt: &Arc<ProjectRt>, delay: Duration) {
        let gen = rt.changes_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let (me, rt) = (self.clone(), rt.clone());
        tokio::spawn(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            if rt.changes_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let _g = rt.changes_lock.lock().await;
            if rt.changes_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            me.compute_changes(&rt).await;
        });
    }

    async fn compute_changes(self: &Arc<Self>, rt: &Arc<ProjectRt>) {
        let result = self.compute_inner(rt).await;
        {
            let mut m = rt.changes.l();
            match result {
                Ok(None) => {} // cached set still valid; state already updated
                Ok(Some((set, selectors, key, manifest))) => {
                    m.state.state = ChangesPhase::Ready;
                    m.state.set = Some(set);
                    m.state.stale = false;
                    m.state.error = None;
                    m.state.error_kind = None;
                    m.state.dbt_output = None;
                    m.state.waiting_for = None;
                    m.selectors = selectors;
                    m.base_key = Some(key);
                    m.manifest = manifest;
                }
                Err(f) => {
                    m.state.state = ChangesPhase::Error;
                    m.state.error = Some(f.message);
                    m.state.error_kind = Some(f.kind);
                    m.state.dbt_output = f.output;
                    m.state.waiting_for = None;
                    m.state.stale = false;
                    // a set computed against another base is no longer worth showing
                    let kind = m.state.kind;
                    if m.state.set.as_ref().is_some_and(|s| s.base.kind != kind) {
                        m.state.set = None;
                        m.selectors.clear();
                        m.base_key = None;
                    }
                }
            }
        }
        self.emit_changes(rt);
    }

    /// Resolves the base cheaply: git calls for git bases, a stat for Production.
    async fn resolve_base(
        &self,
        rt: &ProjectRt,
        ctx: &Ctx,
        kind: ChangeBaseKind,
    ) -> Result<Resolved, Fail> {
        match kind {
            ChangeBaseKind::Production => {
                let Some(folder) = ctx.row.defer_path.as_ref().map(PathBuf::from) else {
                    return Err(Fail::new(
                        ChangesErrorKind::NoProdManifest,
                        "No production manifest yet: pick the folder that holds it with defer in \
                         the command bar.",
                    ));
                };
                let m = folder.join("manifest.json");
                let key = blocking(move || manifest_key(&m))
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(|| {
                        Fail::new(
                            ChangesErrorKind::NoProdManifest,
                            format!(
                                "There is no manifest.json in {}. Pick the folder that holds the \
                                 production manifest.json with defer in the command bar.",
                                folder.display()
                            ),
                        )
                    })?;
                Ok(Resolved {
                    kind,
                    key: format!("production:{}:{}:{}", folder.display(), key.0, key.1),
                    repo: None,
                    sha: None,
                    default_branch: None,
                    prod: Some(folder),
                    snapshot: None,
                })
            }
            ChangeBaseKind::MyDev => {
                let (cache, id) = (self.cache_dir.clone(), rt.id);
                let found = blocking(move || {
                    let d = my_dev::existing(&cache, id)?;
                    let key = manifest_key(&d.join("manifest.json"))?;
                    Some((d, key))
                })
                .await
                .ok()
                .flatten();
                let Some((folder, key)) = found else {
                    return Err(Fail::new(
                        ChangesErrorKind::NoMyDevSnapshot,
                        "Build something first. Your next successful build or run in loupe \
                         records what it put in your dev schema.",
                    ));
                };
                let snapshot = self
                    .store
                    .call(move |c| {
                        let Some(s) = store::my_dev_snapshot(c, id)? else {
                            return Ok(None);
                        };
                        let command = store::run_command(c, s.run_id)?;
                        Ok(Some((s, command)))
                    })
                    .await
                    .ok()
                    .flatten();
                Ok(Resolved {
                    kind,
                    key: format!("myDev:{}:{}", key.0, key.1),
                    repo: None,
                    sha: None,
                    default_branch: None,
                    prod: Some(folder),
                    snapshot,
                })
            }
            ChangeBaseKind::Uncommitted | ChangeBaseKind::Branch => {
                let info = git::repo_info(&ProcessGit, &rt.dir).await?;
                let (sha, default_branch) = if kind == ChangeBaseKind::Uncommitted {
                    (info.head.clone(), None)
                } else {
                    let d = git::default_branch(&ProcessGit, &rt.dir).await?;
                    if git::on_default_branch(info.branch.as_deref(), &d) {
                        let short = d.strip_prefix("origin/").unwrap_or(&d).to_string();
                        return Err(GitError::OnDefaultBranch(short).into());
                    }
                    let mb = git::merge_base(&ProcessGit, &rt.dir, "HEAD", &d).await?;
                    (mb, Some(d))
                };
                Ok(Resolved {
                    kind,
                    key: format!("{}:{sha}", kind.as_str()),
                    repo: Some(info),
                    sha: Some(sha),
                    default_branch,
                    prod: None,
                    snapshot: None,
                })
            }
        }
    }

    /// One computation. `Ok(None)`: the cached set is still valid for this base and manifest.
    #[allow(clippy::type_complexity)]
    async fn compute_inner(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
    ) -> Result<Option<(ChangeSet, Vec<String>, String, Option<(u128, u64)>)>, Fail> {
        let id = rt.id;
        let kind = self.stored_kind(id).await;
        let ctx = self
            .ctx(rt)
            .await
            .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        let available = self.available_kinds(rt, &ctx).await;
        {
            let mut m = rt.changes.l();
            m.state.kind = kind;
            m.state.available_kinds = available;
        }
        let resolved = self.resolve_base(rt, &ctx, kind).await?;
        let mpath = ctx.target_dir(&rt.dir).join("manifest.json");
        let mkey = blocking(move || manifest_key(&mpath)).await.ok().flatten();
        {
            let mut m = rt.changes.l();
            let force = std::mem::take(&mut m.force);
            let cached = m.state.state == ChangesPhase::Ready
                && !m.state.stale
                && m.state.set.as_ref().is_some_and(|s| {
                    s.base.kind == kind
                        && s.plan.target == ctx.row.target.clone().or_else(|| ctx.default_target())
                })
                && m.base_key.as_deref() == Some(resolved.key.as_str())
                && m.manifest == mkey;
            if cached && !force {
                return Ok(None);
            }
        }

        let info = self.dbt_info(&ctx.env, &rt.dir).await;
        if let Some(p) = info.problem {
            return Err(Fail::new(ChangesErrorKind::Dbt, p));
        }

        // The project's dbt lock: wait (and say for what) while a run holds it.
        let guard = match rt.dbt_lock.clone().try_lock_owned() {
            Ok(g) => g,
            Err(_) => {
                {
                    let mut m = rt.changes.l();
                    m.state.state = ChangesPhase::Waiting;
                    m.state.waiting_for = Some(self.waiting_label(rt));
                }
                self.emit_changes(rt);
                rt.dbt_lock.clone().lock_owned().await
            }
        };
        {
            let mut m = rt.changes.l();
            m.state.state = ChangesPhase::Computing;
            m.state.waiting_for = None;
        }
        self.emit_changes(rt);
        let out = self
            .compute_locked(rt, &ctx, &resolved, info.version.as_deref())
            .await;
        drop(guard);
        self.clone().drain_parse(rt.clone());
        let (set, selectors) = out?;
        Ok(Some((set, selectors, resolved.key, mkey)))
    }

    /// The active run's label, e.g. "build 37/212".
    fn waiting_label(&self, rt: &ProjectRt) -> String {
        let ids = rt.active.l().clone();
        let runs = self.runs.l();
        let running = ids
            .iter()
            .filter_map(|i| runs.get(i))
            .find(|h| h.live.l().summary.status == "running");
        match running {
            Some(h) => {
                let l = h.live.l();
                let word = l
                    .summary
                    .command
                    .split_whitespace()
                    .next()
                    .unwrap_or("dbt")
                    .to_string();
                let done: u32 = l
                    .counts()
                    .iter()
                    .filter(|(s, _)| s.as_str() != "running")
                    .map(|(_, n)| *n)
                    .sum();
                match l.summary.total {
                    Some(t) => format!("{word} {done}/{t}"),
                    None => word,
                }
            }
            None => "dbt parse".into(),
        }
    }

    /// Everything that needs dbt, with the lock held: the base parse (git bases), both ls calls,
    /// then classification and impact.
    async fn compute_locked(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        ctx: &Ctx,
        r: &Resolved,
        dbt_version: Option<&str>,
    ) -> Result<(ChangeSet, Vec<String>), Fail> {
        let id = rt.id;
        let log_dir = self.cache_dir.join("logs").join(id.to_string());
        let ls_dir = self.cache_dir.join("ls").join(id.to_string());
        let profiles_dir = profiles::profiles_path(&rt.dir, &ctx.env.merged())
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let base_dir = match (&r.prod, &r.repo, &r.sha) {
            (Some(p), _, _) => p.clone(),
            (None, Some(info), Some(sha)) => {
                self.ensure_base(
                    rt,
                    ctx,
                    info,
                    sha,
                    dbt_version,
                    profiles_dir.as_deref(),
                    &log_dir,
                )
                .await?
            }
            _ => {
                return Err(Fail::new(
                    ChangesErrorKind::Dbt,
                    "loupe lost track of the base.",
                ))
            }
        };

        let mut rows = Vec::new();
        for kind in [LsKind::Modified, LsKind::SnapshotBody] {
            let args =
                compute::ls_args(&base_dir, &ls_dir, &log_dir, profiles_dir.as_deref(), kind);
            let (args, _) = runner::final_args(&args, ctx.row.target.as_deref(), None, false);
            let cap = self
                .capture(ctx, &rt.dir, &args)
                .await
                .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
            if !cap.success {
                return Err(Fail {
                    kind: ChangesErrorKind::Dbt,
                    message: "dbt ls failed, so loupe could not find what changed.".into(),
                    output: Some(dbt_output(&cap)),
                });
            }
            rows.extend(compute::parse_ls_events(&cap.stdout));
        }

        let (cur_path, base_path) = (ls_dir.join("manifest.json"), base_dir.join("manifest.json"));
        let (current, basem) = blocking(move || -> Result<(SlimManifest, SlimManifest), String> {
            let read = |p: &Path| -> Result<SlimManifest, String> {
                let b =
                    std::fs::read(p).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
                SlimManifest::from_slice(&b)
                    .map_err(|e| format!("Could not read {}: {e}", p.display()))
            };
            Ok((read(&cur_path)?, read(&base_path)?))
        })
        .await
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;

        let (files, uncommitted, ahead) = match (&r.repo, &r.sha) {
            (Some(info), Some(sha)) => {
                let files = git::changed_files(&ProcessGit, &rt.dir, sha, &info.prefix).await?;
                let unc = git::uncommitted_count(&ProcessGit, &rt.dir).await.ok();
                let ahead = match r.kind {
                    ChangeBaseKind::Branch => {
                        git::commits_ahead(&ProcessGit, &rt.dir, sha).await.ok()
                    }
                    _ => None,
                };
                (files, unc, ahead)
            }
            _ => (vec![], None, None),
        };

        let latest = rt.latest();
        let status = |u: &str| latest.get(u).map(|l| l.status.status.clone());
        let git_files = r.sha.as_ref().and(r.repo.as_ref()).map(|_| files.as_slice());
        let classified = compute::classify(&rows, &basem, &current, git_files, status);
        let built = self
            .store
            .call(move |c| store::successful_nodes(c, id))
            .await
            .unwrap_or_default();
        let (impact, exposures) = compute::impact(
            &current,
            &classified.roots,
            &compute::Local {
                status: &status,
                built: &built,
            },
        );
        let unmapped = compute::unmapped_files(&files, &classified.roots, &current, &basem);

        // defer is offered on every base when a production manifest is set; it starts on only
        // when the project's defer toggle is on too (ruling 23)
        let defer = prod_folder(ctx);
        let defer_default = defer.is_some() && ctx.row.defer_enabled;
        let short = |s: &str| s.chars().take(7).collect::<String>();
        let label = match r.kind {
            ChangeBaseKind::Uncommitted => {
                format!(
                    "vs HEAD at {}, {} uncommitted files",
                    short(r.sha.as_deref().unwrap_or("")),
                    uncommitted.unwrap_or(0)
                )
            }
            ChangeBaseKind::Branch => format!(
                "vs merge base of {} and {} at {}, {} commits, {} uncommitted files",
                r.repo
                    .as_ref()
                    .and_then(|i| i.branch.clone())
                    .unwrap_or_else(|| "HEAD".into()),
                r.default_branch.as_deref().unwrap_or(""),
                short(r.sha.as_deref().unwrap_or("")),
                ahead.unwrap_or(0),
                uncommitted.unwrap_or(0)
            ),
            ChangeBaseKind::Production => format!(
                "vs {}, includes changes merged since you branched",
                base_dir.join("manifest.json").display()
            ),
            // the page adds when the snapshot was last updated and links that run
            ChangeBaseKind::MyDev => "vs your dev schema".into(),
        };
        let manifest_path = r.prod.as_ref().map(|p| p.join("manifest.json"));
        let manifest_age = match r.kind {
            ChangeBaseKind::Production => manifest_path.as_deref().and_then(age_secs),
            _ => None,
        };
        let target = ctx.row.target.clone().or_else(|| ctx.default_target());
        let history = self
            .store
            .call(move |c| plan::history(c, id, target))
            .await
            .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        let runs = crate::run_state::runs_dir(&self.cache_dir, id);
        let manifest_at = current.metadata.generated_at.clone();
        let (plan, classified, impact) = blocking(move || {
            let signatures = plan::read(&ls_dir.join("manifest.json"), None).unwrap_or_default();
            let plan = plan::plan(
                &current,
                &classified.roots,
                &impact,
                &classified.selectors,
                history,
                &signatures,
                &runs,
            );
            (plan, classified, impact)
        })
        .await
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        let set = ChangeSet {
            plan,
            base: ChangeBase {
                kind: r.kind,
                label,
                sha: r.sha.clone(),
                default_branch: r.default_branch.clone(),
                commits_ahead: ahead,
                uncommitted_files: uncommitted,
                manifest_path: manifest_path.map(|p| p.display().to_string()),
                manifest_age,
                includes_merged_note: r.kind == ChangeBaseKind::Production,
                snapshot_at: r.snapshot.as_ref().map(|(s, _)| s.taken_at.clone()),
                snapshot_run_id: r.snapshot.as_ref().map(|(s, _)| s.run_id),
                snapshot_run_command: r.snapshot.as_ref().and_then(|(_, c)| c.clone()),
            },
            command: ChangeCommand {
                changed: compute::build_command(&classified.selectors, false, None),
                impacted: compute::build_command(&classified.selectors, true, None),
                defer: defer.as_deref().map(compute::defer_flags),
                defer_default,
                state_selector: compute::state_selector(&base_dir),
            },
            roots: classified.roots,
            impact,
            exposures,
            files,
            unmapped_files: unmapped,
            computed_at: now(),
            manifest_at,
        };
        Ok((set, classified.selectors))
    }

    /// The parsed base for a git sha (changes spec D3, ruling 13): a cache hit, or `git archive`
    /// into `<key>.tmp`, renamed to `<key>`, then `dbt parse` there. Returns `<key>/target`.
    #[allow(clippy::too_many_arguments)]
    async fn ensure_base(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        ctx: &Ctx,
        info: &RepoInfo,
        sha: &str,
        dbt_version: Option<&str>,
        profiles_dir: Option<&Path>,
        log_dir: &Path,
    ) -> Result<PathBuf, Fail> {
        let base_lock = git::show_file(&ProcessGit, &rt.dir, sha, "package-lock.yml").await;
        let base_hash = base::lock_hash(base_lock.as_deref());
        let head_lock_path = rt.dir.join("package-lock.yml");
        let packages = rt.dir.join("dbt_packages");
        let (head_hash, head_has_packages) = blocking(move || {
            let lock = std::fs::read_to_string(&head_lock_path).ok();
            (base::lock_hash(lock.as_deref()), packages.is_dir())
        })
        .await
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        // The env values (.env and overrides) go in the key too: env_var() shapes the manifest.
        let env_hash = base::lock_hash(Some(&ctx.env.fingerprint()));
        let key = base::cache_key(
            sha,
            ctx.row.target.as_deref(),
            dbt_version,
            &format!("{base_hash}-{env_hash}"),
        );
        let project_dir = base::project_dir(&self.cache_dir, rt.id);
        let key_dir = project_dir.join(&key);
        let kd = key_dir.clone();
        if let Ok(Some(target)) = blocking(move || {
            let hit = base::hit(&kd);
            if hit.is_some() {
                base::touch(&kd);
            }
            hit
        })
        .await
        {
            return Ok(target);
        }

        // Miss: extract into <key>.tmp, copy packages when the locks match, rename to <key>.
        let copy = base::should_copy_packages(&base_hash, &head_hash, head_has_packages);
        let (top, sha_s, kd, head_packages) = (
            info.top.clone(),
            sha.to_string(),
            key_dir.clone(),
            rt.dir.join("dbt_packages"),
        );
        blocking(move || -> Result<(), String> {
            let tmp = base::prepare_tmp(&kd)?;
            git::archive(&top, &sha_s, &tmp.join("src"))?;
            if copy {
                base::copy_dir(&head_packages, &tmp.join("dbt_packages"))?;
            }
            std::fs::rename(&tmp, &kd).map_err(|e| format!("Could not move {}: {e}", tmp.display()))
        })
        .await
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;

        let args = base::parse_args(&key_dir, profiles_dir, log_dir);
        let (args, _) = runner::final_args(&args, ctx.row.target.as_deref(), None, false);
        let cwd = base::project_in(&key_dir, &info.prefix);
        let cap = self
            .capture(ctx, &cwd, &args)
            .await
            .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        let kd = key_dir.clone();
        let pd = project_dir.clone();
        let target = blocking(move || {
            let t = base::hit(&kd);
            base::prune(&pd, base::KEEP);
            t
        })
        .await
        .map_err(|e| Fail::new(ChangesErrorKind::Dbt, e))?;
        match target {
            Some(t) if cap.success => Ok(t),
            _ => {
                let output = dbt_output(&cap);
                let needs_install = !copy && base_lock.is_some();
                if needs_install && looks_offline(&output) {
                    Err(Fail {
                        kind: ChangesErrorKind::Offline,
                        message: "Parsing the base needs its packages, and installing them \
                                  failed. Are you offline?"
                            .into(),
                        output: Some(output),
                    })
                } else {
                    Err(Fail {
                        kind: ChangesErrorKind::Dbt,
                        message: format!(
                            "dbt parse failed on the base commit {}.",
                            sha.chars().take(7).collect::<String>()
                        ),
                        output: Some(output),
                    })
                }
            }
        }
    }
}
