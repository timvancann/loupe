#![allow(dead_code)]

use loupe_lib::core::{Core, EventSink};
use loupe_lib::store::Store;
use loupe_lib::types::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Collector {
    pub updates: Mutex<Vec<RunUpdate>>,
    pub index: Mutex<Vec<IndexUpdated>>,
    pub changes: Mutex<Vec<ChangesUpdated>>,
}

impl EventSink for Collector {
    fn run_update(&self, u: &RunUpdate) {
        self.updates.lock().unwrap().push(u.clone());
    }
    fn index_updated(&self, u: &IndexUpdated) {
        self.index.lock().unwrap().push(u.clone());
    }
    fn changes_updated(&self, u: &ChangesUpdated) {
        self.changes.lock().unwrap().push(u.clone());
    }
}

impl Collector {
    pub fn for_run(&self, run_id: RunId) -> Vec<RunUpdate> {
        self.updates
            .lock()
            .unwrap()
            .iter()
            .filter(|u| u.run_id == run_id)
            .cloned()
            .collect()
    }
    pub fn finished(&self, run_id: RunId) -> Option<RunUpdate> {
        self.for_run(run_id).into_iter().find(|u| u.finished)
    }
}

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A core on an in-memory store, with its cache dir in a fresh OS temp folder (never inside a
/// project). The folder is kept after the test, like dbt's own scratch output.
pub fn core(grace: Duration, watch: bool) -> (Arc<Core>, Arc<Collector>) {
    let sink = Arc::new(Collector::default());
    let cache = tempfile::tempdir().unwrap().keep();
    let core = Core::with_options(
        Store::open_in_memory().unwrap(),
        sink.clone(),
        cache,
        grace,
        watch,
    );
    (core, sink)
}

pub async fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    f()
}

pub async fn wait_finished(sink: &Collector, run_id: RunId, timeout: Duration) -> RunUpdate {
    assert!(
        wait_until(timeout, || sink.finished(run_id).is_some()).await,
        "run {run_id} did not finish within {timeout:?}"
    );
    sink.finished(run_id).unwrap()
}

#[cfg(unix)]
pub fn make_executable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}
