//! The Health page's async glue (plan Task 7, changes spec §3). The parsers live in
//! `crate::health`; this file starts the checks as runs and stores their results.
//!
//! A stored result's `payload_json` is `{"summary": ..., "payload": ...}`: the summary line is
//! written once, when the check finishes, next to its typed payload.

use super::{blocking, Core, LockExt, ProjectRt, RunHandle, R};
use crate::artifacts::manifest::Manifest;
use crate::dbt::runner::DeferMode;
use crate::health::{connection, drift, freshness};
use crate::store;
use crate::types::*;
use crate::util::now;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct Stored<P> {
    summary: String,
    payload: P,
}

/// `<target>/manifest.json` as Health reads it for sources; empty when missing or unreadable.
fn read_sources(target: &std::path::Path) -> freshness::SourcesManifest {
    std::fs::read(target.join("manifest.json"))
        .ok()
        .and_then(|b| freshness::SourcesManifest::from_slice(&b).ok())
        .unwrap_or_default()
}

fn decode<P: DeserializeOwned>(
    row: &store::HealthRow,
    kind: HealthCheckKind,
) -> Option<HealthResult<P>> {
    let s: Stored<P> = serde_json::from_str(&row.payload_json).ok()?;
    let status: HealthStatus =
        serde_json::from_value(serde_json::Value::String(row.status.clone())).ok()?;
    Some(HealthResult {
        kind,
        ran_at: row.ran_at.clone(),
        status,
        summary: s.summary,
        payload: s.payload,
    })
}

impl Core {
    async fn save_health<P: Serialize>(
        &self,
        id: ProjectId,
        kind: HealthCheckKind,
        status: HealthStatus,
        summary: String,
        payload: P,
    ) -> R<()> {
        let row = store::HealthRow {
            kind: kind.as_str().into(),
            ran_at: now(),
            status: status.as_str().into(),
            payload_json: serde_json::to_string(&Stored { summary, payload })
                .map_err(|e| e.to_string())?,
        };
        self.store
            .call(move |c| store::upsert_health(c, id, &row))
            .await
    }

    /// Starts a check as a normal run: connection `debug --connection`, freshness
    /// `source freshness`, catalog `docs generate --write-catalog` (then drift). Drift needs no
    /// dbt run: it computes from the artifacts, stores the result and returns None.
    /// Plan Task 7, ruling 10.
    pub async fn run_health_check(
        self: &Arc<Self>,
        id: ProjectId,
        kind: HealthCheckKind,
    ) -> R<Option<RunId>> {
        let args: &[&str] = match kind {
            HealthCheckKind::Drift => {
                let rt = self.rt(id).await?;
                self.store_drift(&rt).await?;
                return Ok(None);
            }
            HealthCheckKind::Connection => &["debug", "--connection"],
            HealthCheckKind::Freshness => &["source", "freshness"],
            HealthCheckKind::Catalog => &["docs", "generate", "--write-catalog"],
        };
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let display = args.join(" ");
        self.start_run_kind(id, args, display, DeferMode::Auto, Some(kind), None)
            .await
            .map(Some)
    }

    /// Called by `finish` for a check run that was not cancelled, before its final update.
    /// The freshness rows of a finished `source freshness` run: its sources.json, its log and the
    /// errors no node claimed.
    pub(super) async fn freshness_of_run(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        h: &RunHandle,
    ) -> Option<FreshnessPayload> {
        let (log, inv, errors) = {
            let l = h.live.l();
            (
                l.log_lines(),
                l.invocation_id.clone(),
                l.stray_errors.clone(),
            )
        };
        let dir = self.ctx(rt).await.ok()?.target_dir(&rt.dir);
        blocking(move || {
            let m = read_sources(&dir);
            let file = std::fs::read(dir.join("sources.json"))
                .ok()
                .filter(|b| inv.is_none() || freshness::invocation_id(b) == inv);
            freshness::from_run(file.as_deref(), &log, &errors, &m)
        })
        .await
        .ok()
    }

    pub(super) async fn health_finished(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        h: &RunHandle,
        kind: HealthCheckKind,
        exit: Option<i32>,
    ) {
        let (log, target) = {
            let l = h.live.l();
            (l.log_lines(), l.summary.target.clone())
        };
        let id = rt.id;
        match kind {
            HealthCheckKind::Connection => {
                let (status, summary, payload) = connection::parse(&log, exit, target.as_deref());
                let _ = self.save_health(id, kind, status, summary, payload).await;
            }
            HealthCheckKind::Freshness => {
                let Some(payload) = self.freshness_of_run(rt, h).await else {
                    return;
                };
                let (status, summary) = if payload.rows.is_empty() && exit != Some(0) {
                    (
                        HealthStatus::Error,
                        "dbt source freshness failed; see the run's log".to_string(),
                    )
                } else {
                    freshness::status(&payload)
                };
                let _ = self.save_health(id, kind, status, summary, payload).await;
            }
            HealthCheckKind::Catalog => {
                if exit == Some(0) {
                    let _ = self.store_drift(rt).await;
                }
            }
            HealthCheckKind::Drift => {}
        }
    }

    /// Computes drift from the project's manifest and catalog.json and stores it.
    async fn store_drift(self: &Arc<Self>, rt: &Arc<ProjectRt>) -> R<()> {
        let id = rt.id;
        let ctx = self.ctx(rt).await?;
        let dir = ctx.target_dir(&rt.dir);
        let built = self
            .store
            .call(move |c| store::successful_nodes(c, id))
            .await?;
        let computed = blocking(move || -> R<Option<DriftPayload>> {
            let Ok(cb) = std::fs::read(dir.join("catalog.json")) else {
                return Ok(None);
            };
            let catalog = drift::Catalog::from_slice(&cb)
                .map_err(|e| format!("Could not read catalog.json: {e}"))?;
            let mb = std::fs::read(dir.join("manifest.json"))
                .map_err(|_| crate::artifacts::NO_MANIFEST.to_string())?;
            let m = Manifest::from_slice(&mb)
                .map_err(|e| format!("Could not read manifest.json: {e}"))?;
            Ok(Some(drift::compute(&m, &catalog, &built)))
        })
        .await??;
        let (status, summary, payload) = match computed {
            Some(p) => {
                let (s, sum) = drift::status(&p);
                (s, sum, p)
            }
            None => (
                HealthStatus::None,
                "no catalog yet: refresh the catalog first".to_string(),
                DriftPayload {
                    catalog_at: None,
                    stale: false,
                    rows: vec![],
                },
            ),
        };
        self.save_health(id, HealthCheckKind::Drift, status, summary, payload)
            .await
    }

    /// The stored results (`store::get_health`) plus `freshnessConfigured`, `sourceCount`,
    /// `topSources` from the manifest and the running check, if any. Plan Task 7.
    pub async fn get_health(self: &Arc<Self>, id: ProjectId) -> R<HealthState> {
        let rt = self.rt(id).await?;
        let ctx = self.ctx(&rt).await?;
        let rows = self.store.call(move |c| store::get_health(c, id)).await?;
        let mut state = HealthState {
            connection: None,
            freshness: None,
            drift: None,
            freshness_configured: 0,
            source_count: 0,
            top_sources: vec![],
            running: None,
        };
        for r in &rows {
            match r.kind.as_str() {
                "connection" => state.connection = decode(r, HealthCheckKind::Connection),
                "freshness" => state.freshness = decode(r, HealthCheckKind::Freshness),
                "drift" => state.drift = decode(r, HealthCheckKind::Drift),
                _ => {}
            }
        }
        let dir = ctx.target_dir(&rt.dir);
        let (configured, count, top) = blocking(move || {
            let m = read_sources(&dir);
            (m.configured(), m.sources.len() as u32, m.top_sources(10))
        })
        .await?;
        state.freshness_configured = configured;
        state.source_count = count;
        state.top_sources = top;
        state.running = self
            .runs
            .l()
            .values()
            .filter(|h| h.project_id == id)
            .find_map(|h| {
                h.kind.map(|kind| HealthRunning {
                    kind,
                    run_id: h.id,
                    started_at: h.live.l().summary.started_at.clone(),
                })
            });
        Ok(state)
    }
}
