//! Insights, freshness history, Diagnostics and run comparison (Wave 6, rulings 12 to 15): the
//! store reads and the source defaults. The maths is in `crate::insights`.

use super::{blocking, Core, R};
use crate::artifacts::run_results::RunResults;
use crate::insights::{self as maths, WINDOW_DAYS};
use crate::locations::target;
use crate::store;
use crate::types::*;
use chrono::{Duration, SecondsFormat, Utc};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Prefer prod, then local, then the first source with saved results.
pub(super) fn default_source(sources: &[String]) -> Option<String> {
    [store::PROD, store::LOCAL]
        .into_iter()
        .find_map(|name| sources.iter().find(|s| *s == name))
        .or_else(|| sources.first())
        .cloned()
}

fn rfc(t: chrono::DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Query id, rows and bytes of a finished local run: what the adapter reported in its
/// run_results.json, with ids from `query_log.sql` next to it.
pub(super) async fn run_costs(
    rr: &RunResults,
    target_dir: Option<PathBuf>,
) -> BTreeMap<String, NodeCost> {
    let costs: BTreeMap<String, NodeCost> = rr
        .results
        .iter()
        .map(|r| (r.unique_id.clone(), r.cost()))
        .filter(|(_, c)| *c != NodeCost::default())
        .collect();
    let Some(dir) = target_dir else {
        return costs;
    };
    let ids = blocking(move || {
        let path = dir.join(target::QUERY_LOG);
        match target::read_lossy(&path) {
            Ok(t) => target::query_ids(&t),
            Err(e) => {
                // a run without a query log is normal; anything else is worth a line
                if e.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("loupe: could not read {}: {e}", path.display());
                }
                BTreeMap::new()
            }
        }
    })
    .await
    .unwrap_or_default();
    target::merge_costs(costs, ids)
}

impl Core {
    /// Per-node trends of one source over the last 14 days against the 14 before (ruling 12).
    /// `source` None picks prod, local or the first available source.
    pub async fn get_insights(
        self: &Arc<Self>,
        id: ProjectId,
        source: Option<String>,
    ) -> R<Insights> {
        self.rt(id).await?;
        let now = Utc::now();
        let since = now - Duration::days(WINDOW_DAYS);
        let from = rfc(since - Duration::days(WINDOW_DAYS));
        let (sources, source, points) = self
            .store
            .call(move |c| {
                let mut sources = store::result_sources(c, id)?;
                // Explicit filters can legitimately have no results yet.
                if let Some(name) = &source {
                    if !sources.contains(name)
                        && (name == store::LOCAL
                            || store::list_locations(c, id)?
                                .iter()
                                .any(|l| &l.name == name))
                    {
                        sources.push(name.clone());
                    }
                }
                let source = source
                    .filter(|s| sources.contains(s))
                    .or_else(|| default_source(&sources))
                    .unwrap_or_else(|| store::LOCAL.to_string());
                let points = store::result_points(c, id, &source, &from)?;
                Ok((sources, source, points))
            })
            .await?;
        let nodes = blocking(move || maths::node_insights(&points, now)).await?;
        Ok(Insights {
            source,
            sources,
            since: rfc(since),
            nodes,
        })
    }

    /// Every stored freshness check, per source and table (Wave 6 task 6).
    pub async fn get_freshness_history(self: &Arc<Self>, id: ProjectId) -> R<FreshnessHistory> {
        self.rt(id).await?;
        let mut tables = self
            .store
            .call(move |c| store::freshness_history(c, id))
            .await?;
        let mut sources: Vec<String> = Vec::new();
        for t in &mut tables {
            if !sources.contains(&t.source) {
                sources.push(t.source.clone());
            }
            let skip = t.points.len().saturating_sub(30);
            t.points.drain(..skip);
        }
        sources.sort_by_key(|s| (s != store::LOCAL, s.clone()));
        Ok(FreshnessHistory {
            default_source: default_source(&sources),
            sources,
            tables,
        })
    }

    /// Log warnings and errors of the last 14 days, local and imported, by event code.
    pub async fn get_diagnostics(self: &Arc<Self>, id: ProjectId) -> R<Diagnostics> {
        let rt = self.rt(id).await?;
        let since = rfc(Utc::now() - Duration::days(WINDOW_DAYS));
        let s = since.clone();
        let lines = self
            .store
            .call(move |c| store::diag_lines(c, id, &s))
            .await?;
        let index = rt.current_index();
        let groups = blocking(move || {
            maths::diagnostics(&lines, |u| {
                index
                    .as_ref()
                    .and_then(|ix| ix.get(u))
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| u.rsplit('.').next().unwrap_or(u).to_string())
            })
        })
        .await?;
        Ok(Diagnostics { since, groups })
    }

    /// A running run's node results only, for the run page's live poll: no log, no store read.
    /// None once the run is no longer live (the page then reads it whole with `get_run`).
    pub fn live_results(&self, run_id: RunId) -> Option<Vec<NodeResult>> {
        use super::LockExt;
        let h = self.runs.l().get(&run_id).cloned()?;
        let results = h.live.l().event_results();
        Some(results)
    }

    /// The run the run page compares with first (Wave 6 task 5).
    pub async fn compare_default(self: &Arc<Self>, run_id: RunId) -> R<Option<CompareDefault>> {
        self.store
            .call(move |c| store::compare_default(c, run_id))
            .await
    }

    /// Stores a freshness check in the history.
    pub(super) async fn keep_freshness(
        &self,
        id: ProjectId,
        source: String,
        checked_at: String,
        rows: Vec<FreshnessRow>,
    ) -> R<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.store
            .call(move |c| store::insert_freshness(c, id, &source, &checked_at, &rows))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::default_source;

    #[test]
    fn prod_first_else_local() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            default_source(&s(&["local", "ci", "prod"])).as_deref(),
            Some("prod")
        );
        assert_eq!(
            default_source(&s(&["local", "ci"])).as_deref(),
            Some("local")
        );
        assert_eq!(default_source(&s(&["ci"])).as_deref(), Some("ci"));
        assert_eq!(default_source(&s(&["local"])).as_deref(), Some("local"));
        assert_eq!(default_source(&[]), None);
    }
}
