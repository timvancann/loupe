//! File watching (spec §7, ruling 1). Watches only the paths dbt_project.yml declares, plus
//! dbt_project.yml, packages.yml and the artifact files under the target path. Changes are
//! debounced: one batch 500 ms after the last change.

use crate::project::DbtProjectFile;
use notify::{EventKind, RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

pub const DEBOUNCE: Duration = Duration::from_millis(500);

const ARTIFACTS: &[&str] = &["manifest.json", "run_results.json", "catalog.json"];
const PARQUET: &[&str] = &["dbt.node_columns.parquet", "dbt.column_lineage.parquet"];
const IGNORED: &[&str] = &[
    "target",
    "dbt_packages",
    ".venv",
    ".git",
    "node_modules",
    "logs",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A .sql/.yml/.yaml file in a source path changed: schedule a parse.
    Source(PathBuf),
    /// An artifact changed: reload the index.
    Artifact,
    /// The target folder (or its info_schema) appeared: start watching it.
    TargetDir,
}

#[derive(Debug, Clone)]
pub struct Scope {
    pub project: PathBuf,
    pub source_dirs: Vec<PathBuf>,
    pub target: PathBuf,
}

impl Scope {
    pub fn new(project: &Path, file: &DbtProjectFile) -> Self {
        Self {
            project: project.to_path_buf(),
            source_dirs: file.source_paths.iter().map(|p| project.join(p)).collect(),
            target: file.target_dir(project),
        }
    }

    fn info_schema(&self) -> PathBuf {
        crate::artifacts::info_schema_dir(&self.target)
    }

    pub fn classify(&self, path: &Path) -> Option<Change> {
        if path == self.target
            || path == self.target.join("info_schema")
            || path == self.info_schema()
        {
            return Some(Change::TargetDir);
        }
        if let Ok(rel) = path.strip_prefix(&self.target) {
            let name = rel.to_str()?;
            if ARTIFACTS.contains(&name) {
                return Some(Change::Artifact);
            }
            let in_info = rel.parent() == Some(Path::new("info_schema/v1"));
            let file = path.file_name()?.to_str()?;
            return (in_info && PARQUET.contains(&file)).then_some(Change::Artifact);
        }
        if path.parent() == Some(self.project.as_path()) {
            let file = path.file_name()?.to_str()?;
            if file == "dbt_project.yml" || file == "packages.yml" {
                return Some(Change::Source(path.to_path_buf()));
            }
        }
        let dir = self.source_dirs.iter().find(|d| path.starts_with(d))?;
        let rel = path.strip_prefix(dir).ok()?;
        let hidden_or_ignored = rel.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            s.starts_with('.') || IGNORED.contains(&s.as_ref())
        });
        if hidden_or_ignored {
            return None;
        }
        let ext = path.extension()?.to_str()?;
        matches!(ext, "sql" | "yml" | "yaml").then(|| Change::Source(path.to_path_buf()))
    }
}

/// Collects items into batches: a batch is handed over once `delay` passes with no new item.
pub async fn debounce<T>(
    mut rx: mpsc::UnboundedReceiver<T>,
    delay: Duration,
    mut on_batch: impl FnMut(Vec<T>),
) {
    loop {
        let Some(first) = rx.recv().await else { return };
        let mut batch = vec![first];
        loop {
            match tokio::time::timeout(delay, rx.recv()).await {
                Ok(Some(x)) => batch.push(x),
                Ok(None) => {
                    on_batch(batch);
                    return;
                }
                Err(_) => break,
            }
        }
        on_batch(batch);
    }
}

/// A running watcher; dropping it stops watching.
pub struct Watcher {
    _inner: Arc<Mutex<notify::RecommendedWatcher>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Starts watching. `on_batch` gets the de-duplicated changes of each debounced batch
/// (`TargetDir` arrives as `Artifact`). Must be called inside a tokio runtime.
pub fn start(
    scope: Scope,
    on_batch: impl Fn(Vec<Change>) + Send + 'static,
) -> Result<Watcher, String> {
    let (tx, rx) = mpsc::unbounded_channel::<Change>();
    let cls = scope.clone();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        for p in &ev.paths {
            if let Some(c) = cls.classify(p) {
                let _ = tx.send(c);
            }
        }
    })
    .map_err(|e| format!("Could not watch the project folder: {e}"))?;
    let watcher = Arc::new(Mutex::new(watcher));
    let watched: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();

    let add = {
        let watcher = watcher.clone();
        let watched = watched.clone();
        move |path: &Path, mode: RecursiveMode| {
            let mut set = watched.lock().unwrap_or_else(|p| p.into_inner());
            if set.contains(path) || !path.exists() {
                return;
            }
            let mut w = watcher.lock().unwrap_or_else(|p| p.into_inner());
            if w.watch(path, mode).is_ok() {
                set.insert(path.to_path_buf());
            }
        }
    };
    add(&scope.project, RecursiveMode::NonRecursive);
    for d in &scope.source_dirs {
        add(d, RecursiveMode::Recursive);
    }
    let watch_target = {
        let scope = scope.clone();
        let add = add.clone();
        move || {
            add(&scope.target, RecursiveMode::NonRecursive);
            add(&scope.info_schema(), RecursiveMode::NonRecursive);
        }
    };
    watch_target();

    let task = tokio::spawn(debounce(rx, DEBOUNCE, move |batch: Vec<Change>| {
        let mut out: Vec<Change> = Vec::new();
        for mut c in batch {
            if c == Change::TargetDir {
                // Artifacts may have been written before the new folder was watched.
                watch_target();
                c = Change::Artifact;
            }
            if !out.contains(&c) {
                out.push(c);
            }
        }
        if !out.is_empty() {
            on_batch(out);
        }
    }));
    Ok(Watcher {
        _inner: watcher,
        task,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        let file = DbtProjectFile::parse("name: x\n").unwrap();
        Scope::new(Path::new("/p"), &file)
    }

    #[test]
    fn classification() {
        let s = scope();
        let src = |p: &str| Some(Change::Source(PathBuf::from(p)));
        assert_eq!(
            s.classify(Path::new("/p/models/a.sql")),
            src("/p/models/a.sql")
        );
        assert_eq!(
            s.classify(Path::new("/p/models/x/schema.yaml")),
            src("/p/models/x/schema.yaml")
        );
        assert_eq!(
            s.classify(Path::new("/p/dbt_project.yml")),
            src("/p/dbt_project.yml")
        );
        assert_eq!(
            s.classify(Path::new("/p/macros/m.sql")),
            src("/p/macros/m.sql")
        );
        assert_eq!(
            s.classify(Path::new("/p/target/manifest.json")),
            Some(Change::Artifact)
        );
        assert_eq!(
            s.classify(Path::new("/p/target/run_results.json")),
            Some(Change::Artifact)
        );
        assert_eq!(
            s.classify(Path::new(
                "/p/target/info_schema/v1/dbt.column_lineage.parquet"
            )),
            Some(Change::Artifact)
        );
        assert_eq!(s.classify(Path::new("/p/target")), Some(Change::TargetDir));
        // ignored
        for p in [
            "/p/logs/query_log.sql",
            "/p/target/compiled/x/models/a.sql",
            "/p/target/info_schema/v1/dbt.models.parquet",
            "/p/models/.hidden.sql",
            "/p/models/a.py.swp",
            "/p/dbt_packages/pkg/models/a.sql",
            "/p/models/notes.md",
            "/p/other/a.sql",
        ] {
            assert_eq!(s.classify(Path::new(p)), None, "{p}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn debounce_emits_once_after_quiet_period() {
        let (tx, rx) = mpsc::unbounded_channel();
        type Batches = Vec<(tokio::time::Instant, Vec<u32>)>;
        let batches: Arc<Mutex<Batches>> = Arc::default();
        let b = batches.clone();
        let start = tokio::time::Instant::now();
        let task = tokio::spawn(debounce(rx, DEBOUNCE, move |batch| {
            b.lock().unwrap().push((tokio::time::Instant::now(), batch));
        }));
        tx.send(1).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        tx.send(2).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            batches.lock().unwrap().is_empty(),
            "still within 500 ms of the last change"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        {
            let got = batches.lock().unwrap();
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].1, vec![1, 2]);
            assert_eq!(got[0].0 - start, Duration::from_millis(800));
        }
        drop(tx);
        task.await.unwrap();
    }
}
