//! The backend's state and every operation the commands expose. Tauri-free, so tests drive it
//! directly; `commands.rs` is a thin layer over this.

use crate::artifacts::{self, NO_MANIFEST};
use crate::changes::my_dev;
use crate::dbt::log::parse_line;
use crate::dbt::runner::{self, DeferMode, SIGINT, SIGKILL};
use crate::dbt::show;
use crate::dbt::state::LiveState;
use crate::index::{
    graph::{critical_path, skipped_downstream},
    test_sql, Index, BROWSABLE,
};
use crate::project::env::{self, Environment};
use crate::project::score::{self, Declaration};
use crate::project::{discover, profiles, DbtProjectFile};
use crate::run_state;
use crate::store::{self, LatestStatus, ProjectRow, Store};
use crate::types::*;
use crate::util::{self, now};
use crate::watch;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, Weak};
use std::time::{Duration, Instant};
use tokio::io::BufReader;
use tokio::sync::Notify;

// `impl Core` blocks for the newer pages, one file each (plan ruling 1). Child modules see this
// file's private fields and helpers.
mod builds;
mod changes;
mod diff;
mod env_vars;
mod health;
mod insights;
mod lineage;
mod locations;
pub mod agents;
mod summary;
mod query_agent;

use changes::ChangesMem;

type R<T> = Result<T, String>;

const GONE: &str = "This project is no longer in loupe. Add its folder again.";
const FLUSH_EVERY: Duration = Duration::from_millis(100);
const RECENT_EDITS: usize = 20;
const VERSION_TIMEOUT: Duration = Duration::from_secs(30);
const SCORE_TIMEOUT: Duration = Duration::from_secs(60);
const SCORE_DEBOUNCE: Duration = Duration::from_millis(500);
const SCORE_FINDINGS: usize = 12;

/// Where run and index events go: the Tauri app in production, a collector in tests.
pub trait EventSink: Send + Sync + 'static {
    fn run_update(&self, u: &RunUpdate);
    fn index_updated(&self, u: &IndexUpdated);
    /// Event "changes-updated": a project's ChangesState changed (rulings 7 and 9).
    fn changes_updated(&self, u: &ChangesUpdated);
}

trait LockExt<T> {
    fn l(&self) -> MutexGuard<'_, T>;
}
impl<T> LockExt<T> for Mutex<T> {
    fn l(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub struct Core {
    summary: Mutex<Option<summary::Request>>,
    pub store: Store,
    sink: Arc<dyn EventSink>,
    projects: Mutex<HashMap<ProjectId, Arc<ProjectRt>>>,
    runs: Mutex<HashMap<RunId, Arc<RunHandle>>>,
    pids: Mutex<HashSet<u32>>,
    seq: AtomicU64,
    cancel_grace: Duration,
    watch: bool,
    /// loupe's own cache folder (ruling 7). Internal dbt calls write only below it:
    /// `bases/<project>/<key>/`, `ls/<project>/`, `logs/<project>/`,
    /// `projects/<project>/show-target/<editor>/`.
    cache_dir: PathBuf,
    /// The running `dbt show` (or inline compile) per project and editor (ruling 6).
    shows: Mutex<HashMap<(ProjectId, ShowEditor), Arc<ShowCall>>>,
    /// Compare with prod: queued and running compares, their outcomes, parsed manifests.
    diff: diff::DiffMem,
}

/// One `dbt show` started for an editor. Shows run outside the dbt lock, so any number can run
/// at once, but a new one for the same editor cancels the previous one.
#[derive(Default)]
struct ShowCall {
    pid: Mutex<Option<u32>>,
    cancelled: AtomicBool,
}

const SHOW_CANCELLED: &str = "Query cancelled.";

pub struct ProjectRt {
    pub id: ProjectId,
    pub dir: PathBuf,
    index: RwLock<Option<Arc<Index>>>,
    index_error: Mutex<Option<String>>,
    loaded: AtomicBool,
    load_lock: tokio::sync::Mutex<()>,
    /// One dbt process per project (D12). tokio's mutex is FIFO, which gives queued runs their order.
    dbt_lock: Arc<tokio::sync::Mutex<()>>,
    parse_dirty: AtomicBool,
    comparison: Mutex<Option<builds::Parsed>>,
    parse_error: Mutex<Option<String>>,
    edits: Mutex<VecDeque<RecentEdit>>,
    latest: RwLock<Arc<HashMap<String, LatestStatus>>>,
    watcher: Mutex<Option<watch::Watcher>>,
    /// Queued and running runs, oldest first.
    active: Mutex<Vec<RunId>>,
    score: Mutex<ScoreState>,
    /// One dbt-score process per project; separate from `dbt_lock`, it only reads the manifest.
    score_lock: tokio::sync::Mutex<()>,
    /// Bumped per scheduled dbt-score run, for the debounce.
    score_gen: AtomicU64,
    /// The Changes page's state and the key it was computed for (plan Task 6, ruling 9).
    changes: Mutex<ChangesMem>,
    /// Bumped per scheduled change-set recompute, for the debounce (the `score_gen` pattern).
    changes_gen: AtomicU64,
    /// One change-set computation per project at a time (single flight). Separate from
    /// `dbt_lock`, which the computation takes for its dbt calls.
    changes_lock: tokio::sync::Mutex<()>,
    changes_start: tokio::sync::Mutex<()>,
    /// One artifact-location scan per project at a time (ruling 11).
    scan_lock: tokio::sync::Mutex<()>,
}

/// The latest dbt-score report for a project, in memory only.
#[derive(Default)]
struct ScoreState {
    report: Option<Arc<score::Report>>,
    /// (mtime, size) of the manifest the latest attempt read.
    manifest: Option<(u128, u64)>,
    computed_at: Option<String>,
    error: Option<String>,
    running: bool,
}

struct RunHandle {
    id: RunId,
    project_id: ProjectId,
    live: Mutex<LiveState>,
    cancelled: AtomicBool,
    cancel: Notify,
    pid: Mutex<Option<u32>>,
    /// A Health check run: its result is parsed and stored when it finishes (ruling 10).
    kind: Option<HealthCheckKind>,
    /// The argv dbt is started with (no `dbt`), for deciding about the My dev snapshot.
    args: Vec<String>,
    /// Only a known matching project target can update My dev.
    on_project_target: bool,
}

/// Everything about a project read fresh from disk and the store.
struct Ctx {
    row: ProjectRow,
    file: R<DbtProjectFile>,
    env: Environment,
    profile: Option<profiles::Profile>,
}

impl Ctx {
    fn default_target(&self) -> Option<String> {
        self.env
            .merged()
            .remove("DBT_TARGET")
            .filter(|s| !s.is_empty())
            .or_else(|| self.profile.as_ref()?.default_target.clone())
    }

    fn target_dir(&self, dir: &Path) -> PathBuf {
        match &self.file {
            Ok(f) => f.target_dir(dir),
            Err(_) => dir.join("target"),
        }
    }
    fn defer_state(&self) -> Option<PathBuf> {
        if self.row.defer_enabled {
            self.row.defer_path.as_ref().map(PathBuf::from)
        } else {
            None
        }
    }
}

impl ProjectRt {
    fn new(id: ProjectId, dir: PathBuf, latest: HashMap<String, LatestStatus>) -> Self {
        Self {
            id,
            dir,
            index: RwLock::new(None),
            index_error: Mutex::new(None),
            loaded: AtomicBool::new(false),
            load_lock: tokio::sync::Mutex::new(()),
            dbt_lock: Arc::new(tokio::sync::Mutex::new(())),
            parse_dirty: AtomicBool::new(false),
            comparison: Mutex::new(None),
            parse_error: Mutex::new(None),
            edits: Mutex::new(VecDeque::new()),
            latest: RwLock::new(Arc::new(latest)),
            watcher: Mutex::new(None),
            active: Mutex::new(Vec::new()),
            score: Mutex::new(ScoreState::default()),
            score_lock: tokio::sync::Mutex::new(()),
            score_gen: AtomicU64::new(0),
            changes: Mutex::new(ChangesMem::default()),
            changes_gen: AtomicU64::new(0),
            changes_lock: tokio::sync::Mutex::new(()),
            changes_start: tokio::sync::Mutex::new(()),
            scan_lock: tokio::sync::Mutex::new(()),
        }
    }

    fn current_index(&self) -> Option<Arc<Index>> {
        self.index.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn latest(&self) -> Arc<HashMap<String, LatestStatus>> {
        self.latest
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn status_of(&self, id: &str) -> Option<String> {
        self.latest().get(id).map(|l| l.status.status.clone())
    }

    fn record_results(&self, results: &[NodeResult], run_id: RunId) {
        let mut map = (*self.latest()).clone();
        for r in results {
            map.insert(
                r.unique_id.clone(),
                LatestStatus {
                    status: NodeStatus {
                        status: r.status.clone(),
                        execution_time: r.execution_time,
                        completed_at: r.completed_at.clone(),
                        run_id: Some(run_id),
                        message: r.message.clone(),
                        failures: r.failures,
                    },
                },
            );
        }
        *self.latest.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(map);
    }
}

fn join_err(e: tokio::task::JoinError) -> String {
    format!("loupe hit an internal error: {e}")
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(f).await.map_err(join_err)
}

/// Name for a unique id the index doesn't know: `model.pkg.name` gives `name`.
fn name_from_id(id: &str) -> String {
    id.split('.').nth(2).unwrap_or(id).to_string()
}

impl Core {
    pub fn new(store: Store, sink: Arc<dyn EventSink>, cache_dir: PathBuf) -> Arc<Self> {
        Self::with_options(store, sink, cache_dir, Duration::from_secs(5), true)
    }

    /// `cache_dir`: loupe's own cache folder. `cancel_grace`: time between SIGINT and SIGKILL.
    /// `watch`: whether to watch project files.
    pub fn with_options(
        store: Store,
        sink: Arc<dyn EventSink>,
        cache_dir: PathBuf,
        cancel_grace: Duration,
        watch: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            summary: Mutex::new(None),
            store,
            sink,
            projects: Mutex::new(HashMap::new()),
            runs: Mutex::new(HashMap::new()),
            pids: Mutex::new(HashSet::new()),
            seq: AtomicU64::new(0),
            cancel_grace,
            watch,
            cache_dir,
            shows: Mutex::new(HashMap::new()),
            diff: diff::DiffMem::default(),
        })
    }

    /// loupe's own cache folder; nothing below it is ever inside a project.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    // ---------------------------------------------------------------- projects

    async fn rt(self: &Arc<Self>, id: ProjectId) -> R<Arc<ProjectRt>> {
        if let Some(rt) = self.projects.l().get(&id) {
            return Ok(rt.clone());
        }
        let row = self
            .store
            .call(move |c| store::get_project(c, id))
            .await?
            .ok_or(GONE)?;
        let latest = self
            .store
            .call(move |c| store::latest_statuses(c, id))
            .await?;
        let rt = Arc::new(ProjectRt::new(id, PathBuf::from(&row.path), latest));
        Ok(self.projects.l().entry(id).or_insert(rt).clone())
    }

    async fn ctx(&self, rt: &ProjectRt) -> R<Ctx> {
        let id = rt.id;
        let row = self
            .store
            .call(move |c| store::get_project(c, id))
            .await?
            .ok_or(GONE)?;
        let dir = rt.dir.clone();
        let overrides = self
            .store
            .call(move |c| store::env_overrides(c, id))
            .await
            .unwrap_or_default();
        blocking(move || {
            let file = DbtProjectFile::read(&dir);
            let env = Environment::find(&dir).with_overrides(&overrides);
            let profile = file
                .as_ref()
                .ok()
                .and_then(|f| f.profile.clone())
                .and_then(|p| profiles::load(&dir, &p, &env.merged()));
            Ctx {
                row,
                file,
                env,
                profile,
            }
        })
        .await
    }

    /// DbtInfo with the version from the SQLite cache, running `dbt --version` on a miss.
    async fn dbt_info(&self, env: &Environment, dir: &Path) -> DbtInfo {
        if !env.dbt_found() {
            return env::dbt_info(env, dir, None);
        }
        let path = env.dbt_path.display().to_string();
        let mtime = env.dbt_mtime().unwrap_or(0);
        let p = path.clone();
        let cached = self
            .store
            .call(move |c| store::cached_version(c, &p, mtime))
            .await
            .ok()
            .flatten();
        let out = match cached {
            Some(o) => Ok(o),
            None => {
                let args = vec!["--version".to_string()];
                let run = runner::capture(&env.dbt_path, dir, &env.dotenv, &args, |_| {});
                match tokio::time::timeout(VERSION_TIMEOUT, run).await {
                    Ok(Ok(c)) if c.success => {
                        let o = c.stdout.join("\n");
                        let o2 = o.clone();
                        let _ = self
                            .store
                            .call(move |c| store::put_version(c, &path, mtime, &o2))
                            .await;
                        Ok(o)
                    }
                    Ok(Ok(c)) => Err(c
                        .stderr
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "it exited with an error".into())),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err("it took longer than 30 seconds".into()),
                }
            }
        };
        env::dbt_info(env, dir, Some(out))
    }

    fn is_running(&self, project_id: ProjectId) -> bool {
        self.runs.l().values().any(|h| h.project_id == project_id)
    }

    async fn project_dto(
        self: &Arc<Self>,
        row: ProjectRow,
        latest_run: Option<RunSummary>,
    ) -> Project {
        let dir = PathBuf::from(&row.path);
        let d = dir.clone();
        let env = blocking(move || Environment::find(&d))
            .await
            .unwrap_or_else(|_| Environment::find(&dir));
        let dbt = self.dbt_info(&env, &dir).await;
        Project {
            id: row.id,
            name: row.name,
            path: row.path,
            dbt,
            running: self.is_running(row.id),
            latest_run,
        }
    }

    pub async fn list_projects(self: &Arc<Self>) -> R<Vec<Project>> {
        let rows = self.store.call(|c| store::list_projects(c)).await?;
        let mut latest = self.store.call(|c| store::latest_runs(c)).await?;
        let mut set = tokio::task::JoinSet::new();
        for (i, row) in rows.into_iter().enumerate() {
            let me = self.clone();
            let lr = latest.remove(&row.id);
            set.spawn(async move { (i, me.project_dto(row, lr).await) });
        }
        let mut out: Vec<(usize, Project)> = set.join_all().await;
        out.sort_by_key(|(i, _)| *i);
        Ok(out.into_iter().map(|(_, p)| p).collect())
    }

    pub async fn add_folder(self: &Arc<Self>, path: String) -> R<Vec<Project>> {
        let root = PathBuf::from(&path);
        let found = blocking(move || -> R<Vec<(String, String)>> {
            // dunce: no `\\?\` prefix on Windows, which dbt, git and explorer don't all accept
            let root = dunce::canonicalize(&root)
                .map_err(|e| format!("Could not open {}: {e}", root.display()))?;
            Ok(discover::find_projects(&root)
                .into_iter()
                .map(|p| {
                    let name = DbtProjectFile::read(&p)
                        .map(|f| f.name)
                        .unwrap_or_else(|_| {
                            p.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        });
                    (p.display().to_string(), name)
                })
                .collect())
        })
        .await??;
        if found.is_empty() {
            return Err(format!(
                "No dbt projects found in {path}. loupe looks for dbt_project.yml files."
            ));
        }
        let ids = self
            .store
            .call(move |c| {
                let mut ids = Vec::new();
                for (p, n) in &found {
                    if let Some(id) = store::insert_project(c, p, n)? {
                        ids.push(id);
                    }
                }
                Ok(ids)
            })
            .await?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(row) = self.store.call(move |c| store::get_project(c, id)).await? {
                out.push(self.project_dto(row, None).await);
            }
        }
        Ok(out)
    }

    pub async fn remove_project(self: &Arc<Self>, id: ProjectId) -> R<()> {
        let active: Vec<RunId> = self
            .runs
            .l()
            .values()
            .filter(|h| h.project_id == id)
            .map(|h| h.id)
            .collect();
        for r in active {
            self.cancel_run(r).await?;
        }
        if let Some(rt) = self.projects.l().remove(&id) {
            rt.watcher.l().take();
        }
        self.store
            .call(move |c| store::delete_project(c, id))
            .await?;
        // its cache (My dev snapshot, run state copies): ids can be reused by a later project
        let dir = self.cache_dir.join("projects").join(id.to_string());
        let removed = blocking(move || match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        })
        .await;
        if let Err(e) = removed.and_then(|r| r) {
            eprintln!("loupe: could not remove the cache of project {id}: {e}");
        }
        Ok(())
    }

    pub async fn get_project(self: &Arc<Self>, id: ProjectId) -> R<ProjectDetail> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        let index = self.index(&rt).await;
        let dbt = self.dbt_info(&ctx.env, &rt.dir).await;
        let latest_run = self
            .store
            .call(move |c| store::latest_local_run(c, id))
            .await?;
        let profile = ctx.profile.clone().unwrap_or_default();
        let chosen = ctx.row.target.clone().or_else(|| ctx.default_target());
        let adapter = chosen
            .as_ref()
            .and_then(|t| profile.adapters.get(t).cloned())
            .or_else(|| index.as_ref().and_then(|i| i.adapter.clone()));
        let index_error = match (&ctx.file, rt.index_error.l().clone()) {
            (Err(e), _) => Some(e.clone()),
            (_, e) => e,
        };
        let parse_error = rt.parse_error.l().clone();
        let env = ctx.env.clone();
        let dbt_score = blocking(move || score::detect(&env))
            .await?
            .map(|d| score_summary(&rt, &d, index.as_deref()));
        Ok(ProjectDetail {
            project: Project {
                id,
                name: ctx
                    .file
                    .as_ref()
                    .map(|f| f.name.clone())
                    .unwrap_or(ctx.row.name.clone()),
                path: ctx.row.path.clone(),
                dbt,
                running: self.is_running(id),
                latest_run,
            },
            targets: profile.targets,
            target: ctx.row.target.clone(),
            default_target: ctx.default_target(),
            adapter,
            defer_path: ctx.row.defer_path.clone(),
            defer_enabled: ctx.row.defer_enabled,
            manifest_parsed_at: index.as_ref().and_then(|i| i.generated_at.clone()),
            counts: index.as_ref().map(|i| i.counts()).unwrap_or_default(),
            index_error,
            parse_error,
            profile: ctx.file.as_ref().ok().and_then(|f| f.profile.clone()),
            dbt_score,
        })
    }

    /// README.md, dbt_project.yml and profiles.yml from the project root, the ones that exist.
    /// A fixed allowlist: no path comes from the UI. Secrets in profiles.yml are masked here,
    /// so they never reach the webview.
    pub async fn project_files(self: &Arc<Self>, id: ProjectId) -> R<Vec<ProjectFile>> {
        let rt = self.rt(id).await?;
        let dir = rt.dir.clone();
        blocking(move || crate::project::files::project_files_in(&dir)).await?
    }

    /// Opens the project folder in Zed, or the OS default app.
    pub async fn open_project_in_editor(self: &Arc<Self>, id: ProjectId) -> R<()> {
        let rt = self.rt(id).await?;
        let dir = rt.dir.clone();
        let mut cmd = match util::find_executable("zed") {
            Some(zed) => util::command(zed),
            None => util::command(util::os_opener()),
        };
        let mut child = cmd
            .arg(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not open {} in an editor: {e}", dir.display()))?;
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        Ok(())
    }

    pub async fn project_home(self: &Arc<Self>, id: ProjectId) -> R<ProjectHome> {
        let rt = self.rt(id).await?;
        let index = self.index(&rt).await;
        let mut attention: Vec<AttentionItem> = rt
            .latest()
            .iter()
            .filter(|(_, l)| matches!(l.status.status.as_str(), "error" | "fail" | "warn"))
            .filter_map(|(uid, l)| {
                let (name, rtype) = match &index {
                    Some(ix) => {
                        let n = ix.get(uid)?; // nodes removed from the project drop out
                        (n.name.clone(), n.resource_type.clone())
                    }
                    None => (
                        name_from_id(uid),
                        uid.split('.').next().unwrap_or("").to_string(),
                    ),
                };
                Some(AttentionItem {
                    unique_id: uid.clone(),
                    name,
                    resource_type: rtype,
                    status: l.status.status.clone(),
                    completed_at: l.status.completed_at.clone(),
                    message: l.status.message.clone(),
                    failures: l.status.failures,
                    run_id: l.status.run_id,
                })
            })
            .collect();
        attention.sort_by(attention_order);
        let recent_runs = self
            .store
            .call(move |c| store::list_runs(c, id, 10))
            .await?;
        let recent_edits = rt.edits.l().iter().cloned().collect();
        let dbt_score = self
            .score_declaration(&rt)
            .await
            .map(|d| score_summary(&rt, &d, index.as_deref()));
        Ok(ProjectHome {
            attention,
            recent_edits,
            recent_runs,
            dbt_score,
        })
    }

    // ---------------------------------------------------------------- dbt-score

    async fn score_declaration(&self, rt: &ProjectRt) -> Option<Declaration> {
        let dir = rt.dir.clone();
        blocking(move || score::detect(&Environment::find(&dir)))
            .await
            .ok()
            .flatten()
    }

    /// Runs dbt-score now (even when the manifest didn't change) and returns the new summary.
    /// None when the project doesn't declare dbt-score.
    pub async fn run_dbt_score(self: &Arc<Self>, id: ProjectId) -> R<Option<ScoreSummary>> {
        let rt = self.rt(id).await?;
        let index = self.index(&rt).await;
        self.score_now(&rt, true).await;
        Ok(self
            .score_declaration(&rt)
            .await
            .map(|d| score_summary(&rt, &d, index.as_deref())))
    }

    /// After an index (re)load: run dbt-score once things settle.
    fn schedule_score(self: &Arc<Self>, rt: &Arc<ProjectRt>) {
        let gen = rt.score_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let (me, rt) = (self.clone(), rt.clone());
        tokio::spawn(async move {
            tokio::time::sleep(SCORE_DEBOUNCE).await;
            if rt.score_gen.load(Ordering::SeqCst) == gen {
                me.score_now(&rt, false).await;
            }
        });
    }

    /// Runs dbt-score when declared and (unless `force`) the manifest changed since the last
    /// attempt. Emits index-updated when it finishes.
    async fn score_now(self: &Arc<Self>, rt: &Arc<ProjectRt>, force: bool) {
        let _g = rt.score_lock.lock().await;
        let Ok(ctx) = self.ctx(rt).await else {
            return;
        };
        let manifest = ctx.target_dir(&rt.dir).join("manifest.json");
        let (env, m) = (ctx.env.clone(), manifest.clone());
        let Ok((decl, key)) = blocking(move || (score::detect(&env), manifest_key(&m))).await
        else {
            return;
        };
        let Some(decl) = decl else {
            *rt.score.l() = ScoreState::default();
            return;
        };
        if key.is_none() || (!force && rt.score.l().manifest == key) {
            return;
        }
        rt.score.l().running = true;
        let result = self
            .score_capture(&decl, &rt.dir, &ctx.env.dotenv, &manifest)
            .await;
        {
            let mut s = rt.score.l();
            s.running = false;
            s.manifest = key;
            match result {
                Ok(r) => {
                    s.report = Some(Arc::new(r));
                    s.computed_at = Some(now());
                    s.error = None;
                }
                Err(e) => s.error = Some(e),
            }
        }
        self.sink.index_updated(&IndexUpdated {
            project_id: rt.id,
            parse_error: rt.parse_error.l().clone(),
        });
    }

    /// `dbt-score lint -f json -m <manifest>` in the project folder, with the project's .env.
    async fn score_capture(
        &self,
        decl: &Declaration,
        dir: &Path,
        dotenv: &[(String, String)],
        manifest: &Path,
    ) -> R<score::Report> {
        let args: Vec<String> = vec![
            "lint".into(),
            "-f".into(),
            "json".into(),
            "-m".into(),
            manifest.display().to_string(),
        ];
        let pid_cell: Mutex<Option<u32>> = Mutex::new(None);
        let run = runner::capture(&decl.binary, dir, dotenv, &args, |pid| {
            *pid_cell.l() = Some(pid);
            self.pids.l().insert(pid);
        });
        let out = tokio::time::timeout(SCORE_TIMEOUT, run).await;
        if let Some(pid) = pid_cell.l().take() {
            self.pids.l().remove(&pid);
            if out.is_err() {
                runner::signal_group(pid, SIGKILL);
            }
        }
        let cap = match out {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => return Err(e.replacen("start dbt at", "start dbt-score at", 1)),
            Err(_) => return Err("dbt-score took longer than 60 seconds and was stopped.".into()),
        };
        blocking(move || score::parse_output(&cap.stdout.join("\n"), &cap.stderr)).await?
    }

    pub async fn set_target(self: &Arc<Self>, id: ProjectId, target: Option<String>) -> R<()> {
        let target = target.filter(|t| !t.trim().is_empty());
        self.store
            .call(move |c| store::set_target(c, id, target.as_deref()))
            .await?;
        let rt = self.projects.l().get(&id).cloned();
        if let Some(rt) = rt {
            self.mark_changes_stale(&rt);
        }
        Ok(())
    }

    pub async fn set_defer(
        self: &Arc<Self>,
        id: ProjectId,
        state_path: Option<String>,
        enabled: bool,
    ) -> R<()> {
        let state_path = state_path.filter(|p| !p.trim().is_empty());
        if enabled {
            let Some(p) = &state_path else {
                return Err(
                    "Pick the folder that holds the production manifest.json first.".into(),
                );
            };
            let pb = PathBuf::from(p);
            if !blocking(move || pb.join("manifest.json").is_file()).await? {
                return Err(format!(
                    "There is no manifest.json in {p}. Pick the folder that holds the production manifest.json."
                ));
            }
        }
        self.store
            .call(move |c| store::set_defer(c, id, state_path.as_deref(), enabled))
            .await
    }

    // ---------------------------------------------------------------- index

    /// The current index, loading it (and starting the watcher) on first use.
    async fn index(self: &Arc<Self>, rt: &Arc<ProjectRt>) -> Option<Arc<Index>> {
        if !rt.loaded.load(Ordering::Acquire) {
            let g = rt.load_lock.lock().await;
            if !rt.loaded.load(Ordering::Acquire) {
                self.load_now(rt).await;
                rt.loaded.store(true, Ordering::Release);
                drop(g);
                self.start_watch(rt).await;
                // Project open: import runs from artifact locations, never failing the open.
                let (me, id) = (self.clone(), rt.id);
                tokio::spawn(async move {
                    let _ = me.sync_locations(id).await;
                });
            }
        }
        rt.current_index()
    }

    async fn index_or_err(self: &Arc<Self>, rt: &Arc<ProjectRt>) -> R<Arc<Index>> {
        match self.index(rt).await {
            Some(i) => Ok(i),
            None => Err(rt
                .index_error
                .l()
                .clone()
                .unwrap_or_else(|| NO_MANIFEST.into())),
        }
    }

    /// Rebuilds the index off the runtime and swaps it in. A failed load keeps the old index.
    async fn reload(self: &Arc<Self>, rt: &Arc<ProjectRt>, emit: bool) {
        {
            let _g = rt.load_lock.lock().await;
            self.load_now(rt).await;
        }
        if emit {
            self.sink.index_updated(&IndexUpdated {
                project_id: rt.id,
                parse_error: rt.parse_error.l().clone(),
            });
        }
    }

    /// Call with `load_lock` held.
    async fn load_now(self: &Arc<Self>, rt: &Arc<ProjectRt>) {
        let dir = rt.dir.clone();
        let built = blocking(move || -> R<(Index, PathBuf)> {
            let file = DbtProjectFile::read(&dir)?;
            let target = file.target_dir(&dir);
            let a = artifacts::load(&target)?;
            Ok((Index::build(a, &file.name), target))
        })
        .await
        .and_then(|r| r);
        match built {
            Ok((ix, target)) => {
                *rt.index.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(ix));
                *rt.index_error.l() = None;
                self.import_run_results(rt, target).await;
                self.schedule_score(rt);
                self.mark_changes_stale(rt);
            }
            Err(e) => *rt.index_error.l() = Some(e),
        }
    }

    /// Stores a run_results.json written outside loupe (a terminal run, or results from before the
    /// project was added) as a run, once per invocation. Skipped while loupe runs dbt itself.
    async fn import_run_results(self: &Arc<Self>, rt: &Arc<ProjectRt>, target: PathBuf) {
        let Ok(_guard) = rt.dbt_lock.clone().try_lock_owned() else {
            return;
        };
        let Ok(Some(rr)) = blocking(move || artifacts::load_run_results(&target)).await else {
            return;
        };
        let Some(inv) = rr.metadata.invocation_id.clone() else {
            return;
        };
        if rr.results.is_empty() {
            return;
        }
        let id = rt.id;
        let inv2 = inv.clone();
        if self
            .store
            .call(move |c| store::has_invocation(c, id, &inv2))
            .await
            .unwrap_or(true)
        {
            return;
        }
        let index = rt.current_index();
        let results = results_from_run_results(&rr, index.as_deref(), &[]);
        let failed = results
            .iter()
            .any(|r| matches!(r.status.as_str(), "error" | "fail" | "runtime error"));
        let mut counts = BTreeMap::new();
        for r in &results {
            *counts.entry(r.status.clone()).or_insert(0) += 1;
        }
        let critical = index
            .as_ref()
            .map(|ix| critical_path(&results, |u| ix.parent_ids(u)))
            .unwrap_or_default();
        let command = format!(
            "{} (outside loupe)",
            rr.args
                .which
                .clone()
                .or(rr.args.command.clone())
                .unwrap_or("dbt".into())
        );
        let started = results.iter().filter_map(|r| r.started_at.clone()).min();
        let finished = rr.metadata.generated_at.clone().unwrap_or_else(now);
        let fr = store::FinishedRun {
            status: if failed { "error" } else { "success" }.into(),
            started_at: started.clone(),
            finished_at: finished,
            counts,
            total: Some(results.len() as u32),
            exit_code: None,
            git_commit: None,
            critical_path: critical,
            log: vec![],
            log_nodes: vec![],
            invocation_id: Some(inv),
        };
        let res = results.clone();
        let stored = self
            .store
            .call(move |c| {
                let run_id = store::insert_run(
                    c,
                    &store::NewRun {
                        project_id: id,
                        command: &command,
                        target: None,
                        deferred: false,
                        status: "running",
                        started_at: started.as_deref(),
                    },
                )?;
                store::finish_run(c, run_id, id, &fr, &res)?;
                Ok(run_id)
            })
            .await;
        if let Ok(run_id) = stored {
            rt.record_results(&results, run_id);
        }
    }

    async fn start_watch(self: &Arc<Self>, rt: &Arc<ProjectRt>) {
        if !self.watch {
            return;
        }
        let dir = rt.dir.clone();
        let Ok(Ok(file)) = blocking(move || DbtProjectFile::read(&dir)).await else {
            return;
        };
        let scope = watch::Scope::new(&rt.dir, &file);
        let core: Weak<Core> = Arc::downgrade(self);
        let weak_rt: Weak<ProjectRt> = Arc::downgrade(rt);
        let started = watch::start(scope, move |changes| {
            if let (Some(core), Some(rt)) = (core.upgrade(), weak_rt.upgrade()) {
                core.on_changes(&rt, changes);
            }
        });
        if let Ok(w) = started {
            *rt.watcher.l() = Some(w);
        }
    }

    fn on_changes(self: &Arc<Self>, rt: &Arc<ProjectRt>, changes: Vec<watch::Change>) {
        let mut artifact = false;
        let mut sources = Vec::new();
        for c in changes {
            match c {
                watch::Change::Artifact => artifact = true,
                watch::Change::Source(p) => sources.push(p),
                watch::Change::TargetDir => {}
            }
        }
        if !sources.is_empty() {
            let index = rt.current_index();
            let saved_at = now();
            let mut edits = rt.edits.l();
            for p in sources {
                let rel = util::slash_path(p.strip_prefix(&rt.dir).unwrap_or(&p));
                let unique_id = index
                    .as_ref()
                    .and_then(|ix| ix.by_file(&rel))
                    .map(|n| n.unique_id.clone());
                edits.retain(|e| e.path != rel);
                edits.push_front(RecentEdit {
                    path: rel,
                    unique_id,
                    saved_at: saved_at.clone(),
                    parse_state: "pending".into(),
                });
            }
            edits.truncate(RECENT_EDITS);
            drop(edits);
            rt.comparison.l().take();
            rt.parse_dirty.store(true, Ordering::SeqCst);
            self.clone().drain_parse(rt.clone());
        }
        if artifact {
            let me = self.clone();
            let rt = rt.clone();
            tokio::spawn(async move { me.reload(&rt, true).await });
        }
    }

    /// Runs `dbt parse` while the project is marked dirty and the dbt lock is free. Whoever holds
    /// the lock calls this again after releasing it, so a request is never lost.
    fn drain_parse(self: Arc<Self>, rt: Arc<ProjectRt>) {
        if !rt.parse_dirty.load(Ordering::SeqCst) {
            return;
        }
        tokio::spawn(async move {
            loop {
                if !rt.parse_dirty.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(guard) = rt.dbt_lock.clone().try_lock_owned() else {
                    return;
                };
                if !rt.parse_dirty.swap(false, Ordering::SeqCst) {
                    return;
                }
                self.parse(&rt).await;
                drop(guard);
            }
        });
    }

    async fn parse(self: &Arc<Self>, rt: &Arc<ProjectRt>) {
        let result: R<()> = async {
            let ctx = self.ctx(rt).await?;
            let info = self.dbt_info(&ctx.env, &rt.dir).await;
            if let Some(p) = info.problem {
                return Err(p);
            }
            let (args, _) = runner::final_args(
                &["parse".to_string()],
                ctx.row.target.as_deref(),
                None,
                false,
            );
            let cap = self.capture(&ctx, &rt.dir, &args).await?;
            let errors: Vec<String> = cap
                .stdout
                .iter()
                .map(|l| parse_line(l))
                .filter(|l| l.level == "error")
                .map(|l| util::clean_dbt_msg(&l.msg))
                .collect();
            if !errors.is_empty() {
                return Err(errors.join("\n"));
            }
            if !cap.success {
                let tail: Vec<String> = cap.stderr.iter().rev().take(20).rev().cloned().collect();
                return Err(format!("dbt parse failed.\n{}", tail.join("\n"))
                    .trim()
                    .to_string());
            }
            self.remember_parse(rt, &ctx).await;
            Ok(())
        }
        .await;
        let state = if result.is_ok() { "parsed" } else { "error" };
        for e in rt
            .edits
            .l()
            .iter_mut()
            .filter(|e| e.parse_state == "pending")
        {
            e.parse_state = state.into();
        }
        *rt.parse_error.l() = result.err();
        self.sink.index_updated(&IndexUpdated {
            project_id: rt.id,
            parse_error: rt.parse_error.l().clone(),
        });
    }

    /// Runs a loupe-internal dbt command (show, parse) to completion, tracking its pid.
    async fn capture(&self, ctx: &Ctx, dir: &Path, args: &[String]) -> R<runner::Captured> {
        let pid_cell: Mutex<Option<u32>> = Mutex::new(None);
        let res = runner::capture(&ctx.env.dbt_path, dir, &ctx.env.dotenv, args, |pid| {
            *pid_cell.l() = Some(pid);
            self.pids.l().insert(pid);
        })
        .await;
        if let Some(pid) = pid_cell.l().take() {
            self.pids.l().remove(&pid);
        }
        res
    }

    pub async fn resource_tree(self: &Arc<Self>, id: ProjectId) -> R<Vec<TreeItem>> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let latest = rt.latest();
        let mut items: Vec<TreeItem> = ix
            .nodes
            .iter()
            .filter(|n| BROWSABLE.contains(&n.resource_type.as_str()))
            .map(|n| TreeItem {
                unique_id: n.unique_id.clone(),
                name: n.name.clone(),
                resource_type: n.resource_type.clone(),
                folder: n.folder.clone(),
                package_name: n.package_name.clone(),
                status: latest.get(&n.unique_id).map(|l| l.status.status.clone()),
            })
            .collect();
        items.sort_by(|a, b| {
            (
                a.resource_type.as_str(),
                a.package_name.as_str(),
                a.folder.as_str(),
                a.name.as_str(),
            )
                .cmp(&(
                    b.resource_type.as_str(),
                    b.package_name.as_str(),
                    b.folder.as_str(),
                    b.name.as_str(),
                ))
        });
        // Macros after the resources: the project's, installed packages' and dbt's own, each
        // under its own top folder.
        items.extend(ix.macros.iter().map(|m| TreeItem {
            unique_id: m.unique_id.clone(),
            name: m.name.clone(),
            resource_type: "macro".into(),
            folder: m.folder.clone(),
            package_name: m.package_name.clone(),
            status: None,
        }));
        Ok(items)
    }

    /// A macro's page: its source, arguments, the macros it calls and is called by, and the
    /// nodes that call it.
    pub async fn get_macro(self: &Arc<Self>, id: ProjectId, unique_id: String) -> R<MacroDetail> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let m = ix
            .macro_info(&unique_id)
            .ok_or_else(|| not_in_project(&unique_id))?;
        let mref = |x: &crate::index::macros::MacroInfo| MacroRef {
            unique_id: x.unique_id.clone(),
            name: x.name.clone(),
            package_name: x.package_name.clone(),
            origin: x.origin,
        };
        let calls: Vec<MacroRef> = m
            .calls
            .iter()
            .filter_map(|c| ix.macro_info(c))
            .map(mref)
            .collect();
        let called_by: Vec<MacroRef> = ix
            .macros
            .iter()
            .filter(|x| x.calls.contains(&m.unique_id))
            .map(mref)
            .collect();
        let latest = rt.latest();
        let mut used_by: Vec<NodeRef> = ix
            .nodes
            .iter()
            .filter(|n| n.macros.contains(&m.unique_id))
            .map(|n| NodeRef {
                unique_id: n.unique_id.clone(),
                name: n.name.clone(),
                resource_type: n.resource_type.clone(),
                status: latest.get(&n.unique_id).map(|l| l.status.status.clone()),
            })
            .collect();
        used_by.sort_by(|a, b| {
            (a.resource_type.as_str(), a.name.as_str())
                .cmp(&(b.resource_type.as_str(), b.name.as_str()))
        });
        let can_open = m.origin != MacroOrigin::Dbt && m.path.is_some();
        Ok(MacroDetail {
            unique_id: m.unique_id.clone(),
            name: m.name.clone(),
            package_name: m.package_name.clone(),
            origin: m.origin,
            path: m.path.clone(),
            description: m.description.clone(),
            arguments: m
                .arguments
                .iter()
                .map(|a| MacroArg {
                    name: a.name.clone(),
                    data_type: a.data_type.clone().filter(|t| !t.is_empty()),
                    description: a.description.clone(),
                })
                .collect(),
            sql: m.sql.clone(),
            calls,
            called_by,
            used_by,
            can_open,
        })
    }

    pub async fn search(self: &Arc<Self>, id: ProjectId, query: String) -> R<Vec<SearchHit>> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        // Runs by `#<id>` or command text (ruling 9): a run id leads, commands trail.
        let runs = self.list_runs(id).await?;
        let by_id = query.trim().starts_with('#');
        let run_hits = crate::index::search::match_runs(&runs, &query, if by_id { 1 } else { 5 });
        let mut hits = ix.search(&query, 50 - run_hits.len());
        if by_id {
            hits.splice(0..0, run_hits);
        } else {
            hits.extend(run_hits);
        }
        Ok(hits)
    }

    pub async fn get_node(self: &Arc<Self>, id: ProjectId, unique_id: String) -> R<NodeDetail> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let n = ix
            .get(&unique_id)
            .ok_or_else(|| not_in_project(&unique_id))?;
        let latest = rt.latest();
        let status = |u: &str| latest.get(u).map(|l| l.status.status.clone());
        let node_ref = |i: &u32| {
            let m = ix.node(*i);
            NodeRef {
                unique_id: m.unique_id.clone(),
                name: m.name.clone(),
                resource_type: m.resource_type.clone(),
                status: status(&m.unique_id),
            }
        };

        // Compiled SQL from <target>/compiled/<package>/<original_file_path> (ruling 4).
        let (compiled_code, compiled_at, compiled_stale) = match &n.path {
            Some(p) if n.raw_code.is_some() => {
                let ctx = self.ctx(&rt).await?;
                let compiled = ctx
                    .target_dir(&rt.dir)
                    .join("compiled")
                    .join(&n.package_name)
                    .join(p);
                let source = (n.package_name == ix.project_name).then(|| rt.dir.join(p));
                blocking(move || {
                    let code = std::fs::read_to_string(&compiled).ok();
                    let at = code.as_ref().and_then(|_| util::mtime_rfc3339(&compiled));
                    let mt = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    let stale = match (
                        code.is_some(),
                        source.as_deref().and_then(mt),
                        mt(&compiled),
                    ) {
                        (true, Some(s), Some(c)) => s > c,
                        _ => false,
                    };
                    (code, at, stale)
                })
                .await?
            }
            _ => (None, None, false),
        };
        // Compiled test SQL, for "Query failing rows".
        let target_dir = match self.ctx(&rt).await {
            Ok(ctx) => Ok(ctx.target_dir(&rt.dir)),
            Err(e) => Err(e),
        };
        let test_files: Vec<(String, Vec<PathBuf>)> = n
            .tests
            .iter()
            .map(|&t| ix.node(t))
            .filter_map(|t| {
                let src = t.test_source.as_ref()?;
                let candidates = match &target_dir {
                    Ok(target) => {
                        test_sql::compiled_candidates(src, &t.package_name, &rt.dir, target)
                    }
                    Err(_) => vec![],
                };
                Some((t.unique_id.clone(), candidates))
            })
            .collect();
        let target_err = target_dir.as_ref().err().cloned();
        // uid -> the SQL, or why there is none
        let test_sql: HashMap<String, Result<String, String>> = blocking(move || {
            test_files
                .into_iter()
                .map(|(u, candidates)| {
                    let found = candidates.iter().find(|p| p.is_file());
                    let res = match (found, &target_err) {
                        (Some(p), _) => std::fs::read_to_string(p).map_err(|e| {
                            eprintln!("loupe: could not read {}: {e}", p.display());
                            format!("Could not read {}: {e}", p.display())
                        }),
                        (None, Some(e)) => Err(format!("No target folder to look in: {e}")),
                        (None, None) => Err(
                            "Not compiled yet. Run the test or `dbt compile` to see its SQL."
                                .to_string(),
                        ),
                    };
                    (u, res)
                })
                .collect()
        })
        .await?;
        // relationships' `to`: a ref or source by name, to its relation
        let resolve = |s: &str| -> Option<String> {
            let (kind, args) = test_sql::parse_ref(s)?;
            let want = args.last()?;
            ix.nodes
                .iter()
                .find(|m| match kind {
                    "source" => {
                        m.resource_type == "source"
                            && &m.name == want
                            && m.source_name.as_deref() == args.first().map(String::as_str)
                    }
                    _ => {
                        matches!(m.resource_type.as_str(), "model" | "seed" | "snapshot")
                            && &m.name == want
                    }
                })
                .and_then(|m| m.relation.clone())
        };
        let report = rt.score.l().report.clone();
        let dbt_score = match report {
            Some(r) => {
                let decl = self.score_declaration(&rt).await;
                decl.and_then(|d| node_score(&r, &unique_id, d.fail_any_item_under))
            }
            None => None,
        };

        Ok(NodeDetail {
            rules: ix.yaml_rules(n),
            unique_id: n.unique_id.clone(),
            name: n.name.clone(),
            resource_type: n.resource_type.clone(),
            materialized: n.materialized.clone(),
            package_name: n.package_name.clone(),
            path: n.path.clone(),
            relation: n.relation.clone(),
            description: n.description.clone(),
            tags: n.tags.clone(),
            raw_code: n.raw_code.clone(),
            compiled_code,
            compiled_at,
            compiled_stale,
            columns: n
                .columns
                .iter()
                .map(|c| ColumnInfo {
                    name: c.name.clone(),
                    data_type: c.data_type.clone(),
                    description: c.description.clone(),
                    tests: c.tests.clone(),
                    meta: c.meta.clone(),
                    constraints: c.constraints.clone(),
                })
                .collect(),
            tests: n
                .tests
                .iter()
                .map(|&t| {
                    let t = ix.node(t);
                    let l = latest.get(&t.unique_id).map(|l| &l.status);
                    TestInfo {
                        unique_id: t.unique_id.clone(),
                        name: t.name.clone(),
                        kind: if t.resource_type == "unit_test" {
                            "unit"
                        } else {
                            "data"
                        }
                        .into(),
                        column: t.test_column.clone(),
                        status: l.map(|l| l.status.clone()),
                        meta: t.meta.clone(),
                        message: l.and_then(|l| l.message.clone()),
                        failures: l.and_then(|l| l.failures),
                        last_run_id: l.and_then(|l| l.run_id),
                        compiled_sql: test_sql
                            .get(&t.unique_id)
                            .and_then(|r| r.as_ref().ok().cloned()),
                        compiled_sql_missing: test_sql
                            .get(&t.unique_id)
                            .and_then(|r| r.as_ref().err().cloned()),
                        failing_rows_sql: t.test_source.as_ref().and_then(|src| {
                            test_sql::failing_rows_sql(
                                t.test_name.as_deref()?,
                                t.test_column.as_deref(),
                                src.kwargs.as_ref(),
                                n.relation.as_deref(),
                                resolve,
                            )
                        }),
                        test_name: t.test_name.clone(),
                        attached_node: t.test_attached.map(|a| ix.node(a).unique_id.clone()),
                    }
                })
                .collect(),
            latest: latest.get(&n.unique_id).map(|l| l.status.clone()),
            parents: n
                .parents
                .iter()
                .filter(|&&p| !ix.node(p).is_test())
                .map(node_ref)
                .collect(),
            children: n
                .children
                .iter()
                .filter(|&&c| !ix.node(c).is_test())
                .map(node_ref)
                .collect(),
            config: n.config.clone(),
            exposure: n.exposure.clone(),
            meta: n.meta.clone(),
            dbt_score,
            test_of: n
                .is_test()
                .then(|| ix.test_of(&unique_id).map(|p| p.unique_id.clone()))
                .flatten(),
            access: n.governance.access.clone(),
            contract_enforced: n.governance.contract_enforced,
            version: n.governance.version.clone(),
            latest_version: n.governance.latest_version.clone(),
            group: n.governance.group.clone(),
            owner: n.governance.owner.clone(),
            source: n.freshness.as_ref().map(|f| SourceInfo {
                loaded_at_field: f.loaded_at_field.clone(),
                warn_after: f.warn_after,
                error_after: f.error_after,
                downstream_models: ix.ix(&unique_id).map_or(0, |i| ix.downstream_models(i)),
            }),
        })
    }

    pub async fn get_lineage(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
        up: u32,
        down: u32,
    ) -> R<Lineage> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let mut lineage = ix
            .lineage(&unique_id, up, down, |u| rt.status_of(u))
            .ok_or_else(|| not_in_project(&unique_id))?;
        let report = rt.score.l().report.clone();
        if let Some(r) = report {
            let threshold = self
                .score_declaration(&rt)
                .await
                .and_then(|d| d.fail_any_item_under);
            for n in &mut lineage.nodes {
                n.score_failing = r.evaluables.get(&n.unique_id).map(|e| e.failing(threshold));
            }
        }
        Ok(lineage)
    }

    pub async fn column_lineage(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
        column: String,
    ) -> R<ColumnLineage> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        if !ix.column_lineage.is_empty() {
            // The parquet is there: show it, whatever the exit code of the run that wrote it
            // (dbt still writes it when only some nodes fail).
            return Ok(ix.column_lineage(&unique_id, &column, ""));
        }
        let ctx = self.ctx(&rt).await?;
        let flavour = self.dbt_info(&ctx.env, &rt.dir).await.flavour;
        let mut out = ix.column_lineage(&unique_id, &column, &flavour);
        // Still no lineage: if the latest Refresh lineage run failed, say so and why.
        let command = REFRESH_LINEAGE.join(" ");
        let last = self
            .store
            .call(move |c| store::latest_run_of(c, id, &command))
            .await?;
        if let Some(run) = last.filter(|r| r.summary.status == "error") {
            out.reason = Some(
                "Refresh lineage failed, so dbt wrote no column lineage. Fix the error below, or \
                 the model that triggers it, and refresh again."
                    .into(),
            );
            out.error = key_error(&run.log);
            out.failed_run = Some(run.summary.id);
        }
        Ok(out)
    }

    /// Candidates for the command bar's completion. The UI caches them per index version.
    pub async fn completions(self: &Arc<Self>, id: ProjectId) -> R<Completions> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let ctx = self.ctx(&rt).await?;
        let targets = ctx.profile.map(|p| p.targets).unwrap_or_default();
        let dir = rt.dir.clone();
        blocking(move || {
            let selectors = std::fs::read_to_string(dir.join("selectors.yml"))
                .map(|t| crate::project::selector_names(&t))
                .unwrap_or_default();
            let mut tags = std::collections::BTreeSet::new();
            let mut folders = std::collections::BTreeSet::new();
            let mut packages = std::collections::BTreeSet::new();
            let mut mats = std::collections::BTreeSet::new();
            let mut nodes = Vec::new();
            for n in &ix.nodes {
                if n.is_test() {
                    continue;
                }
                tags.extend(n.tags.iter().cloned());
                packages.insert(n.package_name.clone());
                if let Some(m) = &n.materialized {
                    mats.insert(m.clone());
                }
                if n.package_name == ix.project_name {
                    if let Some(p) = &n.path {
                        let mut d = Path::new(p).parent();
                        while let Some(x) = d.filter(|x| !x.as_os_str().is_empty()) {
                            folders.insert(x.to_string_lossy().into_owned());
                            d = x.parent();
                        }
                    }
                }
                if !BROWSABLE.contains(&n.resource_type.as_str()) {
                    continue;
                }
                let selector = match n.resource_type.as_str() {
                    "source" => format!(
                        "source:{}.{}",
                        n.source_name.as_deref().unwrap_or(""),
                        n.name
                    ),
                    "exposure" => format!("exposure:{}", n.name),
                    _ => n.name.clone(),
                };
                nodes.push(CompletionNode {
                    name: n.name.clone(),
                    resource_type: n.resource_type.clone(),
                    path: n.path.clone(),
                    selector,
                });
            }
            Completions {
                nodes,
                tags: tags.into_iter().collect(),
                folders: folders.into_iter().collect(),
                packages: packages.into_iter().collect(),
                materializations: mats.into_iter().collect(),
                selectors,
                macros: ix.macro_names.clone(),
                targets,
            }
        })
        .await
    }

    pub async fn list_refs(self: &Arc<Self>, id: ProjectId) -> R<Vec<RefName>> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let mut set: Vec<RefName> = ix
            .nodes
            .iter()
            .filter_map(|n| {
                let (kind, name) = match n.resource_type.as_str() {
                    "model" | "seed" | "snapshot" => ("ref", n.name.clone()),
                    "source" => (
                        "source",
                        format!("{}.{}", n.source_name.as_deref().unwrap_or(""), n.name),
                    ),
                    _ => return None,
                };
                Some(RefName {
                    kind: kind.into(),
                    name,
                    columns: n
                        .columns
                        .iter()
                        .map(|c| RefColumn {
                            name: c.name.clone(),
                            data_type: c.data_type.clone(),
                        })
                        .collect(),
                })
            })
            .collect();
        // same-named nodes from two packages: one entry, the first one's columns
        set.sort_by(|a, b| (&a.kind, &a.name).cmp(&(&b.kind, &b.name)));
        set.dedup_by(|a, b| a.kind == b.kind && a.name == b.name);
        Ok(set)
    }

    // ---------------------------------------------------------------- runs

    pub async fn run_command(self: &Arc<Self>, id: ProjectId, command: String) -> R<RunId> {
        let args = runner::parse_user_command(&command)?;
        let display = shell_words::join(&args);
        self.start_run(id, args, display).await
    }

    pub async fn refresh_lineage(self: &Arc<Self>, id: ProjectId) -> R<RunId> {
        let args: Vec<String> = REFRESH_LINEAGE.map(String::from).to_vec();
        let display = args.join(" ");
        self.start_run(id, args, display).await
    }

    async fn start_run(
        self: &Arc<Self>,
        id: ProjectId,
        user_args: Vec<String>,
        display: String,
    ) -> R<RunId> {
        self.start_run_kind(id, user_args, display, DeferMode::Auto, None, None)
            .await
    }

    /// Retain the origin for Health result parsing and live Changes build feedback.
    async fn start_run_kind(
        self: &Arc<Self>,
        id: ProjectId,
        user_args: Vec<String>,
        display: String,
        defer: DeferMode,
        kind: Option<HealthCheckKind>,
        change_build: Option<BuildWhich>,
    ) -> R<RunId> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        let (defer, favor_state) = match defer {
            DeferMode::Auto => (ctx.defer_state(), false),
            DeferMode::Off => (None, false),
            DeferMode::On(folder) => (Some(folder), true),
        };
        let runner::ExecutionPlan {
            args,
            deferred,
            target: shown_target,
            on_project_target,
        } = runner::execution_plan(
            &user_args,
            ctx.row.target.as_deref(),
            ctx.default_target().as_deref(),
            defer.as_deref(),
            favor_state,
        );
        let (cmd, tgt) = (display.clone(), shown_target.clone());
        let run_id = self
            .store
            .call(move |c| {
                store::insert_run(
                    c,
                    &store::NewRun {
                        project_id: id,
                        command: &cmd,
                        target: tgt.as_deref(),
                        deferred,
                        status: "queued",
                        started_at: None,
                    },
                )
            })
            .await?;
        let summary = RunSummary {
            change_build,
            id: run_id,
            project_id: id,
            command: display,
            target: shown_target,
            deferred,
            status: "queued".into(),
            started_at: None,
            finished_at: None,
            counts: BTreeMap::new(),
            total: None,
            source: store::LOCAL.into(),
            git_sha: None,
            git_branch: None,
            first_failure: None,
        };
        let h = Arc::new(RunHandle {
            id: run_id,
            project_id: id,
            live: Mutex::new(LiveState::new(summary)),
            cancelled: AtomicBool::new(false),
            cancel: Notify::new(),
            pid: Mutex::new(None),
            kind,
            args,
            on_project_target,
        });
        self.runs.l().insert(run_id, h.clone());
        rt.active.l().push(run_id);
        self.flush(&h, false);
        tokio::spawn(self.clone().run_task(rt, h, ctx.env));
        Ok(run_id)
    }

    /// Emits while holding the run's lock, so two flushes (the ticker and `finish`) can't send
    /// their updates out of seq order and leave the UI on a stale "running" summary.
    fn flush(&self, h: &RunHandle, finished: bool) {
        let mut live = h.live.l();
        if let Some(u) = live.take_update(&self.seq, finished) {
            self.sink.run_update(&u);
        }
    }

    async fn run_task(self: Arc<Self>, rt: Arc<ProjectRt>, h: Arc<RunHandle>, env: Environment) {
        let guard = tokio::select! {
            g = rt.dbt_lock.clone().lock_owned() => Some(g),
            _ = h.cancel.notified() => None,
        };
        let mut exit = None;
        if guard.is_some() && !h.cancelled.load(Ordering::SeqCst) {
            let started = now();
            {
                let mut l = h.live.l();
                l.set_status("running");
                l.summary.started_at = Some(started.clone());
            }
            let id = h.id;
            let _ = self
                .store
                .call(move |c| store::mark_run_started(c, id, &started))
                .await;
            self.flush(&h, false);
            exit = self.execute(&rt, &h, &env).await;
        }
        self.finish(&rt, &h, exit).await;
        drop(guard);
        self.drain_parse(rt);
    }

    /// Runs the dbt process, feeding its output into the live state. Returns the exit code, or
    /// None when dbt never started (the reason is in the log).
    async fn execute(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        h: &Arc<RunHandle>,
        env: &Environment,
    ) -> Option<i32> {
        let info = self.dbt_info(env, &rt.dir).await;
        if let Some(p) = info.problem {
            h.live.l().push_log(p);
            return None;
        }
        // Cancelled while loupe was still reading the project: don't start dbt at all.
        if h.cancelled.load(Ordering::SeqCst) {
            return None;
        }
        let mut child = match runner::spawn(&env.dbt_path, &rt.dir, &env.dotenv, &h.args) {
            Ok(c) => c,
            Err(e) => {
                h.live.l().push_log(runner::start_error(&env.dbt_path, &e));
                return None;
            }
        };
        let pid = child.id();
        if let Some(pid) = pid {
            *h.pid.l() = Some(pid);
            self.pids.l().insert(pid);
            if h.cancelled.load(Ordering::SeqCst) {
                self.interrupt(h.clone(), pid);
            }
        }
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let hh = h.clone();
        let err_task = tokio::spawn(async move {
            runner::for_each_line(BufReader::new(stderr), |l| hh.live.l().push_log(l)).await;
        });
        let me = self.clone();
        let hh = h.clone();
        let flusher = tokio::spawn(async move {
            let mut tick = tokio::time::interval(FLUSH_EVERY);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                me.flush(&hh, false);
            }
        });
        runner::for_each_line(BufReader::new(stdout), |l| {
            let parsed = parse_line(&l);
            h.live.l().apply(parsed);
        })
        .await;
        let status = child.wait().await;
        let _ = err_task.await;
        flusher.abort();
        if let Some(pid) = pid {
            self.pids.l().remove(&pid);
        }
        *h.pid.l() = None;
        match status {
            Ok(s) => Some(s.code().unwrap_or(-1)),
            Err(e) => {
                h.live
                    .l()
                    .push_log(format!("dbt stopped unexpectedly: {e}"));
                Some(-1)
            }
        }
    }

    async fn finish(self: &Arc<Self>, rt: &Arc<ProjectRt>, h: &Arc<RunHandle>, exit: Option<i32>) {
        let cancelled = h.cancelled.load(Ordering::SeqCst);
        let status = if cancelled {
            "cancelled"
        } else if exit == Some(0) {
            "success"
        } else {
            "error"
        };
        let (inv, event_results) = {
            let mut l = h.live.l();
            if status != "success" {
                l.close_in_flight();
            }
            if status == "error" && !l.completed {
                if let Some(code) = exit {
                    l.push_log(format!("dbt exited with code {code} before it finished."));
                }
            }
            (l.invocation_id.clone(), l.event_results())
        };

        // Final statuses from run_results.json when it belongs to this invocation.
        let index = self.index(rt).await;
        let target = match self.ctx(rt).await {
            Ok(c) => Some(c.target_dir(&rt.dir)),
            Err(_) => None,
        };
        let rr = match (&inv, target.clone()) {
            (Some(inv), Some(t)) => blocking(move || artifacts::load_run_results(&t))
                .await
                .ok()
                .flatten()
                .filter(|rr| rr.metadata.invocation_id.as_deref() == Some(inv.as_str())),
            _ => None,
        };
        let mut results = match &rr {
            Some(rr) => results_from_run_results(rr, index.as_deref(), &event_results),
            None => event_results,
        };
        // Freshness writes no run_results.json and its events carry no message: say per source
        // how old it is against its limits, or why it could not be checked.
        let freshness_run = h.live.l().summary.command.starts_with("source freshness");
        if freshness_run && !cancelled {
            if let Some(p) = self.freshness_of_run(rt, h).await {
                let why: HashMap<&str, String> = p
                    .rows
                    .iter()
                    .map(|r| (r.unique_id.as_str(), crate::health::freshness::describe(r)))
                    .collect();
                for r in results.iter_mut().filter(|r| r.message.is_none()) {
                    if let Some(m) = why.get(r.unique_id.as_str()).filter(|m| !m.is_empty()) {
                        r.message = Some(m.clone());
                    }
                }
                // freshness history (Wave 6): every local check, kept per source table
                // a failure costs only the history entry: the check itself is stored below
                if let Err(e) = self
                    .keep_freshness(rt.id, store::LOCAL.into(), now(), p.rows.clone())
                    .await
                {
                    eprintln!("loupe: could not keep freshness history: {e}");
                }
            }
        }
        // query ids, rows and bytes (ruling 15), only from this run's own artifacts
        let costs = match &rr {
            Some(rr) => insights::run_costs(rr, target.clone()).await,
            None => BTreeMap::new(),
        };
        let critical = index
            .as_ref()
            .map(|ix| critical_path(&results, |u| ix.parent_ids(u)))
            .unwrap_or_default();
        let git_commit = git_commit(&rt.dir).await;
        let finished_at = now();

        let (fr, lines) = {
            let mut l = h.live.l();
            for r in &results {
                l.set_final(&r.unique_id, &r.status);
            }
            l.set_status(status);
            l.summary.finished_at = Some(finished_at.clone());
            l.summary.counts = l.counts();
            let lines = l.parsed_lines();
            let fr = store::FinishedRun {
                status: status.into(),
                started_at: l.summary.started_at.clone(),
                finished_at,
                counts: l.summary.counts.clone(),
                total: l.summary.total,
                exit_code: exit,
                git_commit,
                critical_path: critical,
                log: l.log_lines(),
                log_nodes: l.log_nodes(),
                invocation_id: inv,
            };
            (fr, lines)
        };
        let (run_id, pid) = (h.id, rt.id);
        let res = results.clone();
        if let Err(e) = self
            .store
            .call(move |c| {
                store::finish_run(c, run_id, pid, &fr, &res)?;
                store::insert_log_lines(c, run_id, pid, &lines)?;
                store::set_node_costs(c, run_id, &costs)
            })
            .await
        {
            h.live.l().push_log(e);
        }
        // The My dev base (spec D9): only with this run's own run_results.json, which also covers
        // failed and cancelled runs (their successful nodes are in dev).
        if let (Some(t), Some(inv)) = (
            target.clone(),
            rr.as_ref().and_then(|r| r.metadata.invocation_id.clone()),
        ) {
            if h.on_project_target && my_dev::counts(&h.args, h.kind.is_some()) {
                self.keep_my_dev(rt, run_id, t, inv, &results).await;
            }
        }
        // Keep this run's state for "Rebuild failed and downstream" (ruling 5), only when
        // run_results.json is this run's own.
        if let (Some(t), true) = (target, rr.is_some()) {
            let cache = self.cache_dir.clone();
            let evidence = rr
                .as_ref()
                .and_then(|r| r.metadata.invocation_id.clone())
                .filter(|_| h.on_project_target && my_dev::counts(&h.args, h.kind.is_some()));
            let built_target = h.live.l().summary.target.clone();
            let saved = blocking(move || {
                let dir = run_state::state_dir(&cache, pid, run_id);
                run_state::save(&t, &dir)?;
                if let Some(inv) = evidence {
                    crate::changes::plan::record(&dir, &inv);
                }
                run_state::prune(&run_state::runs_dir(&cache, pid), run_state::KEEP)
            })
            .await;
            if let Some(target) =
                built_target.filter(|_| h.kind.is_none() && builds::eligible(&h.args))
            {
                if let Err(e) = self.remember_builds(pid, target, Some(run_id)).await {
                    eprintln!("loupe: could not save built definitions: {e}");
                }
            }
            if let Ok(Err(e)) = saved {
                eprintln!("loupe: could not keep the state of run {run_id}: {e}");
            }
        }
        rt.record_results(&results, run_id);
        self.mark_changes_stale(rt);
        if let (Some(kind), false) = (h.kind, cancelled) {
            self.health_finished(rt, h, kind, exit).await;
        }
        self.runs.l().remove(&run_id);
        rt.active.l().retain(|r| *r != run_id);
        self.flush(h, true);
    }

    pub async fn cancel_run(self: &Arc<Self>, run_id: RunId) -> R<()> {
        let Some(h) = self.runs.l().get(&run_id).cloned() else {
            return Ok(());
        };
        h.cancelled.store(true, Ordering::SeqCst);
        h.cancel.notify_one();
        let pid = *h.pid.l();
        if let Some(pid) = pid {
            self.interrupt(h, pid);
        }
        Ok(())
    }

    /// SIGINT to the run's process group, then SIGKILL after the grace period if it still runs.
    fn interrupt(&self, h: Arc<RunHandle>, pid: u32) {
        runner::signal_group(pid, SIGINT);
        let grace = self.cancel_grace;
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            if *h.pid.l() == Some(pid) {
                runner::signal_group(pid, SIGKILL);
            }
        });
    }

    pub async fn active_run(self: &Arc<Self>, id: ProjectId) -> R<Option<LiveRun>> {
        let ids: Vec<RunId> = match self.projects.l().get(&id) {
            Some(rt) => rt.active.l().clone(),
            None => return Ok(None),
        };
        let runs = self.runs.l();
        let handles: Vec<&Arc<RunHandle>> = ids.iter().filter_map(|i| runs.get(i)).collect();
        let pick = handles
            .iter()
            .find(|h| h.live.l().summary.status == "running")
            .or_else(|| handles.first());
        Ok(pick.map(|h| h.live.l().snapshot()))
    }

    pub async fn list_runs(self: &Arc<Self>, id: ProjectId) -> R<Vec<RunSummary>> {
        let mut runs = self
            .store
            .call(move |c| store::list_runs(c, id, 200))
            .await?;
        self.overlay_live(&mut runs);
        Ok(runs)
    }

    /// Queued and running runs carry their live summary rather than the stored row.
    fn overlay_live(&self, runs: &mut [RunSummary]) {
        let live = self.runs.l();
        for r in runs.iter_mut() {
            if let Some(h) = live.get(&r.id) {
                let mut s = h.live.l().summary.clone();
                s.counts = h.live.l().counts();
                *r = s;
            }
        }
    }

    pub async fn get_run(self: &Arc<Self>, run_id: RunId) -> R<RunDetail> {
        let live = self.runs.l().get(&run_id).cloned();
        let row = self
            .store
            .call(move |c| store::get_run(c, run_id))
            .await?
            .ok_or("This run is no longer in loupe's history.")?;
        if let Some(h) = live {
            let (summary, results, log, log_nodes, log_lines) = {
                let l = h.live.l();
                (
                    l.snapshot().summary,
                    l.event_results(),
                    l.log_lines(),
                    l.log_nodes(),
                    l.parsed_lines(),
                )
            };
            let skipped_downstream = self.skipped_downstream(summary.project_id, &results).await;
            return Ok(RunDetail {
                summary,
                results,
                log,
                critical_path: vec![],
                git_commit: None,
                skipped_downstream,
                log_nodes,
                state_path: None,
                log_lines,
                costs: BTreeMap::new(),
            });
        }
        let (results, log_lines, costs) = self
            .store
            .call(move |c| {
                Ok((
                    store::node_results(c, run_id)?,
                    store::log_lines(c, run_id)?,
                    store::node_costs(c, run_id)?,
                ))
            })
            .await?;
        let skipped_downstream = self
            .skipped_downstream(row.summary.project_id, &results)
            .await;
        let state_path = (row.summary.source == store::LOCAL)
            .then(|| run_state::existing(&self.cache_dir, row.summary.project_id, run_id))
            .flatten()
            .map(|p| p.display().to_string());
        Ok(RunDetail {
            summary: row.summary,
            results,
            log: row.log,
            critical_path: row.critical_path,
            git_commit: row.git_commit,
            skipped_downstream,
            log_nodes: row.log_nodes,
            state_path,
            log_lines,
            costs,
        })
    }

    /// Skipped nodes below each failure of a run, over the project's current DAG. Empty when
    /// the project or its index can't be loaded.
    async fn skipped_downstream(
        self: &Arc<Self>,
        project_id: ProjectId,
        results: &[NodeResult],
    ) -> BTreeMap<String, Vec<String>> {
        if !results.iter().any(|r| r.status == "skipped") {
            return BTreeMap::new();
        }
        let Ok(rt) = self.rt(project_id).await else {
            return BTreeMap::new();
        };
        match self.index(&rt).await {
            Some(ix) => skipped_downstream(results, |u| ix.child_ids(u)),
            None => BTreeMap::new(),
        }
    }

    pub async fn node_history(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
    ) -> R<Vec<NodeHistoryEntry>> {
        self.store
            .call(move |c| store::node_history(c, id, &unique_id))
            .await
    }

    // ---------------------------------------------------------------- data

    pub async fn preview(
        self: &Arc<Self>,
        id: ProjectId,
        unique_id: String,
        limit: u32,
    ) -> R<QueryResult> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let n = ix
            .get(&unique_id)
            .ok_or_else(|| not_in_project(&unique_id))?;
        let selector = match n.resource_type.as_str() {
            "source" => format!(
                "source:{}.{}",
                n.source_name.as_deref().unwrap_or(""),
                n.name
            ),
            "model" | "seed" | "snapshot" => n.name.clone(),
            other => {
                return Err(format!(
                    "loupe can preview models, seeds, snapshots and sources, not a {other}."
                ))
            }
        };
        let args = ["show", "--select", &selector].map(String::from).to_vec();
        let mut result = self.show(&rt, ShowEditor::Preview, args, limit).await?;
        result.relation = n.relation.clone();
        Ok(result)
    }

    /// Runs the query and records it in the history with its duration and row count (a
    /// cancelled query is not recorded).
    pub async fn run_sql(
        self: &Arc<Self>,
        id: ProjectId,
        sql: String,
        limit: u32,
    ) -> R<QueryResult> {
        let rt = self.rt(id).await?;
        let (body, typed_limit) = show::strip_limit(&sql);
        if body.trim().is_empty() {
            return Err("Type a query to run.".into());
        }
        let start = Instant::now();
        let limit = typed_limit.unwrap_or(limit);
        let res = self
            .show(
                &rt,
                ShowEditor::Sql,
                vec!["show".into(), "--inline".into(), body],
                limit,
            )
            .await;
        let stats = match &res {
            Ok(r) => Some((Some(r.elapsed_ms), Some(r.rows.len() as u64), r.truncated)),
            Err(e) if e == SHOW_CANCELLED => None,
            Err(_) => Some((Some(start.elapsed().as_millis() as u64), None, false)),
        };
        if let Some((elapsed, rows, truncated)) = stats {
            let keep = sql.trim().to_string();
            self.store
                .call(move |c| store::add_query(c, id, &keep, elapsed, rows, truncated))
                .await?;
        }
        res
    }

    /// Keeps an edited query in the history without running it (before a hand-off replaces
    /// the SQL page's draft). A query already in the history is left alone.
    pub async fn save_query(self: &Arc<Self>, id: ProjectId, sql: String) -> R<()> {
        let sql = sql.trim().to_string();
        if sql.is_empty() {
            return Ok(());
        }
        self.store
            .call(move |c| store::save_draft(c, id, &sql))
            .await
    }

    /// `dbt compile --inline`: the SQL the query sends, for the SQL page's Compiled toggle.
    pub async fn compile_sql(self: &Arc<Self>, id: ProjectId, sql: String) -> R<String> {
        let rt = self.rt(id).await?;
        let body = sql.trim().trim_end_matches(';').trim_end().to_string();
        if body.is_empty() {
            return Err("Type a query to compile.".into());
        }
        let ctx = self.ctx(&rt).await?;
        if let Some(p) = self.dbt_info(&ctx.env, &rt.dir).await.problem {
            return Err(p);
        }
        let args = vec!["compile".into(), "--inline".into(), body];
        let defer = ctx.defer_state();
        let (mut args, _) =
            runner::final_args(&args, ctx.row.target.as_deref(), defer.as_deref(), false);
        args.extend(self.show_paths(rt.id, ShowEditor::Compile));
        let cap = self
            .capture_show(&ctx, &rt, ShowEditor::Compile, &args)
            .await?;
        show::parse_compiled(&cap.stdout, &cap.stderr)
    }

    /// `dbt show` outside the dbt lock (ruling 6): it writes only to its own target and log
    /// folders under the cache, so it runs during a build and next to other shows.
    async fn show(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        editor: ShowEditor,
        mut args: Vec<String>,
        limit: u32,
    ) -> R<QueryResult> {
        let ctx = self.ctx(rt).await?;
        let info = self.dbt_info(&ctx.env, &rt.dir).await;
        if let Some(p) = info.problem {
            return Err(p);
        }
        let limit = if limit == 0 { 100 } else { limit };
        args.extend([
            "--limit".into(),
            limit.to_string(),
            "--output".into(),
            "json".into(),
        ]);
        let defer = ctx.defer_state();
        let plan = runner::execution_plan(
            &args,
            ctx.row.target.as_deref(),
            ctx.default_target().as_deref(),
            defer.as_deref(),
            false,
        );
        let mut args = plan.args;
        args.extend(self.show_paths(rt.id, editor));
        let ran_at = now();
        let start = Instant::now();
        let cap = self.capture_show(&ctx, rt, editor, &args).await?;
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let rows = show::parse_output(&cap.stdout, &cap.stderr)?;
        Ok(QueryResult {
            target: plan.target,
            ran_at,
            defer_path: defer.map(|p| p.display().to_string()),
            relation: None,
            columns: rows.columns,
            // rows that fill the limit are only a lower bound: there may be more
            truncated: rows.rows.len() as u64 >= u64::from(limit),
            rows: rows.rows,
            elapsed_ms,
            limit,
        })
    }

    /// `--target-path` and `--log-path` for an editor's shows, under
    /// `<cache>/projects/<id>/`: never the project's own target, so no lock is needed. One
    /// target folder per editor, so two editors' shows never write the same files.
    fn show_paths(&self, id: ProjectId, editor: ShowEditor) -> [String; 4] {
        let base = self.cache_dir.join("projects").join(id.to_string());
        [
            "--target-path".into(),
            base.join("show-target")
                .join(editor.dir_name())
                .display()
                .to_string(),
            "--log-path".into(),
            base.join("show-logs").display().to_string(),
        ]
    }

    /// `capture` for a show: registers the call under its editor, cancelling the editor's
    /// previous show, and returns `SHOW_CANCELLED` when it was cancelled.
    async fn capture_show(
        &self,
        ctx: &Ctx,
        rt: &ProjectRt,
        editor: ShowEditor,
        args: &[String],
    ) -> R<runner::Captured> {
        let key = (rt.id, editor);
        let call = Arc::new(ShowCall::default());
        let prev = self.shows.l().insert(key, call.clone());
        if let Some(prev) = prev {
            self.stop_show(&prev);
        }
        let res = runner::capture(&ctx.env.dbt_path, &rt.dir, &ctx.env.dotenv, args, |pid| {
            self.pids.l().insert(pid);
            *call.pid.l() = Some(pid);
            // cancelled between registering and spawning: stop_show found no pid to signal
            if call.cancelled.load(Ordering::SeqCst) {
                self.signal_show(&call, pid);
            }
        })
        .await;
        if let Some(pid) = call.pid.l().take() {
            self.pids.l().remove(&pid);
        }
        {
            let mut shows = self.shows.l();
            if shows.get(&key).is_some_and(|c| Arc::ptr_eq(c, &call)) {
                shows.remove(&key);
            }
        }
        if call.cancelled.load(Ordering::SeqCst) {
            return Err(SHOW_CANCELLED.into());
        }
        res
    }

    /// Cancel on the SQL page or the Data tab: stops that editor's running show, if any.
    pub async fn cancel_show(self: &Arc<Self>, id: ProjectId, editor: ShowEditor) -> R<()> {
        let call = self.shows.l().get(&(id, editor)).cloned();
        if let Some(call) = call {
            self.stop_show(&call);
        }
        Ok(())
    }

    fn stop_show(&self, call: &Arc<ShowCall>) {
        call.cancelled.store(true, Ordering::SeqCst);
        let pid = *call.pid.l();
        if let Some(pid) = pid {
            self.signal_show(call, pid);
        }
    }

    /// As runs are cancelled: SIGINT to the process group, SIGKILL after the grace period if
    /// it still runs.
    fn signal_show(&self, call: &Arc<ShowCall>, pid: u32) {
        runner::signal_group(pid, SIGINT);
        let (call, grace) = (call.clone(), self.cancel_grace);
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            if *call.pid.l() == Some(pid) {
                runner::signal_group(pid, SIGKILL);
            }
        });
    }

    pub async fn query_history(self: &Arc<Self>, id: ProjectId) -> R<Vec<QueryHistoryEntry>> {
        self.store.call(move |c| store::query_history(c, id)).await
    }

    pub async fn open_in_editor(self: &Arc<Self>, id: ProjectId, unique_id: String) -> R<()> {
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        // A node, or a macro of the project or an installed package.
        let (path, package, name) = match ix.get(&unique_id) {
            Some(n) => (n.path.clone(), n.package_name.clone(), n.name.clone()),
            None => {
                let m = ix
                    .macro_info(&unique_id)
                    .ok_or_else(|| not_in_project(&unique_id))?;
                if m.origin == MacroOrigin::Dbt {
                    return Err(
                        "dbt's built-in macros ship inside dbt, not as a file to open.".into(),
                    );
                }
                (m.path.clone(), m.package_name.clone(), m.name.clone())
            }
        };
        let rel = path.ok_or("This node has no file to open.")?;
        let file = util::native_path(&if package == ix.project_name {
            rt.dir.join(&rel)
        } else {
            rt.dir.join("dbt_packages").join(&package).join(&rel)
        });
        let line = {
            let (f, dir) = (file.clone(), rt.dir.clone());
            blocking(move || -> R<usize> {
                if !f.is_file() {
                    return Err(format!("Could not find {} on disk.", f.display()));
                }
                // The path comes from the manifest: only open files that really live in the project
                let inside = match (f.canonicalize(), dir.canonicalize()) {
                    (Ok(f), Ok(d)) => f.starts_with(d),
                    _ => false,
                };
                if !inside {
                    return Err(format!(
                        "{} is outside the project folder, so loupe won't open it.",
                        f.display()
                    ));
                }
                Ok(find_line(&f, &name))
            })
            .await??
        };
        let mut cmd = match util::find_executable("zed") {
            Some(zed) => {
                let mut c = util::command(zed);
                c.arg(format!("{}:{line}", file.display()));
                c
            }
            None => {
                let mut c = util::command(util::os_opener());
                c.arg(&file);
                c
            }
        };
        let mut child = cmd
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not open {} in an editor: {e}", file.display()))?;
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        Ok(())
    }

    /// Kills every dbt process loupe started (app exit).
    pub fn kill_all(&self) {
        for pid in self.pids.l().iter() {
            runner::signal_group(*pid, SIGKILL);
        }
    }
}

/// loupe's Refresh lineage command: dbt's static analysis writes the column lineage parquet.
const REFRESH_LINEAGE: [&str; 4] = [
    "compile",
    "--generate-info-schema",
    "--static-analysis",
    "strict",
];

/// The line that explains why a run failed: a Rust panic from dbt (with its message, which
/// dbt prints on the next line), else the first error-level event, else dbt's exit line.
fn key_error(log: &[String]) -> Option<String> {
    let line = |s: &str| util::truncate(s.trim(), 400);
    if let Some(i) = log
        .iter()
        .position(|l| l.contains("panicked at") || l.trim_start().starts_with("panic:"))
    {
        let head = log[i].trim().trim_start_matches("panic:").trim();
        let next = log.get(i + 1).map(|s| s.trim()).filter(|s| !s.is_empty());
        let at = head
            .strip_prefix("panicked at ")
            .map(|s| s.trim_end_matches(':'));
        return Some(match (at, next) {
            (Some(at), Some(msg)) if head.ends_with(':') => {
                line(&format!("{msg} (dbt panicked at {at})"))
            }
            _ => line(head),
        });
    }
    // Log lines are "<ts> <level> <msg>".
    let error = log.iter().find_map(|l| {
        let mut parts = l.splitn(3, char::is_whitespace);
        let (_, level) = (parts.next()?, parts.next()?);
        (level == "error").then(|| util::clean_dbt_msg(parts.next().unwrap_or("")))
    });
    error
        .filter(|m| !m.is_empty())
        .map(|m| line(&m))
        .or_else(|| {
            log.iter()
                .rev()
                .find(|l| l.starts_with("dbt exited"))
                .map(|l| line(l))
        })
}

/// (mtime, size) of a file, to tell whether the manifest changed since dbt-score last read it.
fn manifest_key(p: &Path) -> Option<(u128, u64)> {
    let m = std::fs::metadata(p).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some((t.as_nanos(), m.len()))
}

fn score_summary(rt: &ProjectRt, decl: &Declaration, ix: Option<&Index>) -> ScoreSummary {
    let s = rt.score.l();
    let t = decl.fail_any_item_under;
    let mut out = ScoreSummary {
        score: None,
        pass: None,
        fail_project_under: decl.fail_project_under,
        fail_any_item_under: t,
        failing_items: 0,
        items_with_findings: 0,
        items: 0,
        computed_at: s.computed_at.clone(),
        running: s.running,
        error: s.error.clone(),
        findings: vec![],
    };
    let Some(r) = &s.report else {
        return out;
    };
    out.score = Some(r.project.score);
    out.pass = Some(r.project.pass && decl.fail_project_under.is_none_or(|f| r.project.score >= f));
    out.items = r.evaluables.len() as u32;
    for (uid, e) in &r.evaluables {
        let failing = e.failing(t);
        let rules: Vec<String> = e
            .results
            .iter()
            .filter(|(_, x)| x.failing())
            .map(|(id, _)| score::rule_name(id).to_string())
            .collect();
        if failing {
            out.failing_items += 1;
        }
        if !failing && rules.is_empty() {
            continue;
        }
        out.items_with_findings += 1;
        let (name, resource_type) = match ix.and_then(|i| i.get(uid)) {
            Some(n) => (n.name.clone(), n.resource_type.clone()),
            None => (
                uid.rsplit('.').next().unwrap_or(uid).to_string(),
                e.kind
                    .clone()
                    .unwrap_or_else(|| uid.split('.').next().unwrap_or("").to_string()),
            ),
        };
        out.findings.push(ScoreItem {
            unique_id: uid.clone(),
            name,
            resource_type,
            score: e.score,
            failing,
            rules,
        });
    }
    out.findings.sort_by(|a, b| {
        b.failing
            .cmp(&a.failing)
            .then(a.score.total_cmp(&b.score))
            .then_with(|| a.name.cmp(&b.name))
    });
    out.findings.truncate(SCORE_FINDINGS);
    out
}

fn severity_rank(s: Option<&str>) -> u8 {
    match s.map(str::to_lowercase).as_deref() {
        Some("critical") => 0,
        Some("high") => 1,
        Some("medium") => 2,
        Some("low") => 3,
        _ => 4,
    }
}

fn node_score(r: &score::Report, unique_id: &str, threshold: Option<f64>) -> Option<NodeScore> {
    let e = r.evaluables.get(unique_id)?;
    let mut rules: Vec<ScoreRule> = e
        .results
        .iter()
        .map(|(id, x)| ScoreRule {
            id: id.clone(),
            name: score::rule_name(id).to_string(),
            result: x.word(),
            severity: x.severity.clone(),
            message: x.message.clone().filter(|m| !m.is_empty()),
            ok: !x.failing(),
            errored: x.errored(),
        })
        .collect();
    rules.sort_by(|a, b| {
        (
            a.ok,
            !a.errored,
            severity_rank(a.severity.as_deref()),
            &a.name,
        )
            .cmp(&(
                b.ok,
                !b.errored,
                severity_rank(b.severity.as_deref()),
                &b.name,
            ))
    });
    Some(NodeScore {
        score: e.score,
        pass: e.pass,
        failing: e.failing(threshold),
        rules,
    })
}

/// Needs attention: errors, then failing tests, then warnings; newest first within each.
fn attention_order(a: &AttentionItem, b: &AttentionItem) -> std::cmp::Ordering {
    let rank = |s: &str| match s {
        "error" | "runtime error" => 0,
        "fail" => 1,
        _ => 2,
    };
    rank(&a.status)
        .cmp(&rank(&b.status))
        .then_with(|| b.completed_at.cmp(&a.completed_at))
        .then_with(|| a.name.cmp(&b.name))
}

fn not_in_project(unique_id: &str) -> String {
    format!("{unique_id} is not in this project's manifest. It may have been renamed or removed.")
}

/// Line of `name: <name>` in a YAML file (for nodes defined in YAML); 1 otherwise.
fn find_line(file: &Path, name: &str) -> usize {
    if !matches!(
        file.extension().and_then(|e| e.to_str()),
        Some("yml" | "yaml")
    ) {
        return 1;
    }
    let Ok(text) = std::fs::read_to_string(file) else {
        return 1;
    };
    text.lines()
        .position(|l| {
            let t = l.trim().trim_start_matches("- ").trim();
            t.strip_prefix("name:")
                .map(|v| v.trim().trim_matches(['"', '\'']))
                == Some(name)
        })
        .map(|i| i + 1)
        .unwrap_or(1)
}

/// NodeResults from run_results.json, names from the index, plus event-only nodes it lacks.
fn results_from_run_results(
    rr: &artifacts::run_results::RunResults,
    index: Option<&Index>,
    events: &[NodeResult],
) -> Vec<NodeResult> {
    let by_event: HashMap<&str, &NodeResult> =
        events.iter().map(|e| (e.unique_id.as_str(), e)).collect();
    let mut out: Vec<NodeResult> = rr
        .results
        .iter()
        .map(|r| {
            let (started_at, completed_at) = r.execute_span();
            let ev = by_event.get(r.unique_id.as_str());
            let (name, resource_type) = match index.and_then(|i| i.get(&r.unique_id)) {
                Some(n) => (n.name.clone(), n.resource_type.clone()),
                None => match ev {
                    Some(e) if !e.name.is_empty() => (e.name.clone(), e.resource_type.clone()),
                    _ => (
                        name_from_id(&r.unique_id),
                        r.unique_id.split('.').next().unwrap_or("").to_string(),
                    ),
                },
            };
            NodeResult {
                unique_id: r.unique_id.clone(),
                name,
                resource_type,
                status: r.status.to_lowercase(),
                thread: r.thread_id.clone(),
                started_at: started_at.or_else(|| ev.and_then(|e| e.started_at.clone())),
                completed_at: completed_at.or_else(|| ev.and_then(|e| e.completed_at.clone())),
                execution_time: r.execution_time,
                message: r
                    .message
                    .clone()
                    .filter(|m| !m.is_empty())
                    .or_else(|| ev.and_then(|e| e.message.clone())),
                failures: r.failures,
            }
        })
        .collect();
    let have: HashSet<String> = out.iter().map(|r| r.unique_id.clone()).collect();
    out.extend(
        events
            .iter()
            .filter(|e| !have.contains(&e.unique_id))
            .cloned(),
    );
    out.sort_by(|a, b| {
        a.started_at
            .cmp(&b.started_at)
            .then_with(|| a.unique_id.cmp(&b.unique_id))
    });
    out
}

async fn git_commit(dir: &Path) -> Option<String> {
    let git = util::find_executable("git")?;
    let run = util::command(git)
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let out = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .ok()?
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::{attention_order, key_error};
    use crate::types::AttentionItem;

    #[test]
    fn attention_lists_errors_then_failing_tests_then_warnings() {
        let item = |name: &str, status: &str, at: &str| AttentionItem {
            unique_id: format!("x.{name}"),
            name: name.into(),
            resource_type: "model".into(),
            status: status.into(),
            completed_at: Some(at.into()),
            message: None,
            failures: None,
            run_id: None,
        };
        let mut v = [
            item("w_new", "warn", "3"),
            item("t_old", "fail", "1"),
            item("e_old", "error", "1"),
            item("t_new", "fail", "2"),
            item("e_new", "error", "2"),
        ];
        v.sort_by(attention_order);
        let names: Vec<&str> = v.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["e_new", "e_old", "t_new", "t_old", "w_new"]);
    }

    fn log(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn key_error_prefers_the_panic_message() {
        let l = log(&[
            "13:22:40 warn  [warning] [RemoteError (dbt1014)]: Failed to download source schema",
            "13:22:41 info  Succeeded model x",
            "panic: panicked at crates/dbt-lineage/src/compute_lineage.rs:601:38:",
            "not yet implemented: extension logical plan lineage analysis",
            "dbt exited with code 2 before it finished.",
        ]);
        assert_eq!(
            key_error(&l).unwrap(),
            "not yet implemented: extension logical plan lineage analysis \
             (dbt panicked at crates/dbt-lineage/src/compute_lineage.rs:601:38)"
        );
    }

    #[test]
    fn key_error_falls_back_to_error_events_then_exit_line() {
        let l = log(&[
            "13:22:40 info  Started",
            "13:22:41 error [error] [Generic (dbt1000)]: Compilation Error in model x",
            "13:22:42 error second",
        ]);
        assert_eq!(key_error(&l).unwrap(), "Compilation Error in model x");
        let l = log(&[
            "13:22:40 info  Started",
            "dbt exited with code 2 before it finished.",
        ]);
        assert_eq!(
            key_error(&l).unwrap(),
            "dbt exited with code 2 before it finished."
        );
        assert_eq!(key_error(&[]), None);
    }
}
