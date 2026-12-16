//! App-wide state handed to every command: the backend core plus the Tauri event sink.

use crate::core::{Core, EventSink};
use crate::store::Store;
use crate::types::*;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub struct AppState {
    pub core: Arc<Core>,
}

impl AppState {
    pub fn new(app: AppHandle, store: Store) -> Self {
        let cache_dir = app
            .path()
            .app_cache_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("loupe"));
        Self {
            core: Core::new(store, Arc::new(TauriSink(app)), cache_dir),
        }
    }
}

struct TauriSink(AppHandle);

impl EventSink for TauriSink {
    fn run_update(&self, u: &RunUpdate) {
        let _ = self.0.emit(EVENT_RUN_UPDATE, u);
    }
    fn index_updated(&self, u: &IndexUpdated) {
        let _ = self.0.emit(EVENT_INDEX_UPDATED, u);
    }
    fn changes_updated(&self, u: &ChangesUpdated) {
        let _ = self.0.emit(EVENT_CHANGES_UPDATED, u);
    }
}
