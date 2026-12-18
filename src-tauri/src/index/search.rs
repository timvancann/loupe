//! Search (spec §4.4, rulings 18 and 9). Tiers, in order: exact or prefix name, fuzzy name,
//! exact or prefix test and macro names, column name, test and macro names containing the
//! query, description substring. dbt's built-in macros are left out. Runs are matched
//! separately (`match_runs`), by `#<id>` or command text.

use super::macros::MacroInfo;
use super::{Ix, Node, BROWSABLE};
use crate::types::{MacroOrigin, RunSummary, SearchHit};
use crate::util::truncate;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::collections::HashSet;

/// Tests and macros matched by name substring, at most this many per query: their names are
/// long and repeat model names, so they'd crowd out the models otherwise.
const SECONDARY_CAP: usize = 10;

pub struct SearchIndex {
    /// Browsable nodes with lowercased name, column names and descriptions.
    entries: Vec<Entry>,
    /// Tests, unit tests and macros, matched by name only.
    secondary: Vec<Secondary>,
}

struct Entry {
    ix: Ix,
    name: String,
    description: String,
    columns: Vec<(String, String)>,
}

struct Secondary {
    name: String,
    hit: SearchHit,
}

impl SearchIndex {
    pub fn new(nodes: &[Node], macros: &[MacroInfo]) -> Self {
        let entries = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| BROWSABLE.contains(&n.resource_type.as_str()))
            .map(|(i, n)| Entry {
                ix: i as Ix,
                name: n.name.to_lowercase(),
                description: n.description.to_lowercase(),
                columns: n
                    .columns
                    .iter()
                    .map(|c| (c.name.to_lowercase(), c.description.to_lowercase()))
                    .collect(),
            })
            .collect();
        // A test's result shows on the node it is attached to.
        let mut parent: Vec<Option<Ix>> = vec![None; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            for &t in &n.tests {
                parent[t as usize].get_or_insert(i as Ix);
            }
        }
        let tests = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_test())
            .map(|(i, n)| Secondary {
                name: n.name.to_lowercase(),
                hit: SearchHit {
                    unique_id: n.unique_id.clone(),
                    name: n.name.clone(),
                    resource_type: n.resource_type.clone(),
                    path: n.path.clone(),
                    matched: "name".into(),
                    column: n.test_column.clone(),
                    snippet: None,
                    parent: parent[i].map(|p| nodes[p as usize].unique_id.clone()),
                    run_id: None,
                    started_at: None,
                },
            });
        // dbt's own macros (the dbt package and the adapter's) are hundreds of internals that
        // would drown the project's; the sidebar still lists them.
        let macros = macros
            .iter()
            .filter(|m| m.origin != MacroOrigin::Dbt)
            .map(|m| Secondary {
                name: m.name.to_lowercase(),
                hit: SearchHit {
                    unique_id: m.unique_id.clone(),
                    name: m.name.clone(),
                    resource_type: "macro".into(),
                    path: Some(match &m.path {
                        Some(p) => format!("{}/{p}", m.package_name),
                        None => m.package_name.clone(),
                    }),
                    matched: "name".into(),
                    column: None,
                    snippet: None,
                    parent: None,
                    run_id: None,
                    started_at: None,
                },
            });
        Self {
            entries,
            secondary: tests.chain(macros).collect(),
        }
    }

    /// Tests and macros whose name equals, starts with or contains the query, in that order.
    /// The first list holds the exact and prefix matches, the second the rest.
    fn secondary_hits(&self, q: &str) -> (Vec<SearchHit>, Vec<SearchHit>) {
        let mut found: Vec<(u8, usize, &Secondary)> = self
            .secondary
            .iter()
            .filter_map(|s| {
                let rank = if s.name == q {
                    0
                } else if s.name.starts_with(q) {
                    1
                } else if s.name.contains(q) {
                    2
                } else {
                    return None;
                };
                Some((rank, s.name.len(), s))
            })
            .collect();
        found.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        found.truncate(SECONDARY_CAP);
        let split = found.partition_point(|f| f.0 < 2);
        let hits: Vec<SearchHit> = found.into_iter().map(|(_, _, s)| s.hit.clone()).collect();
        let mut lead = hits;
        let rest = lead.split_off(split);
        (lead, rest)
    }

    pub fn search(&self, nodes: &[Node], query: &str, limit: usize) -> Vec<SearchHit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        let mut hits: Vec<SearchHit> = Vec::new();
        let mut named: HashSet<Ix> = HashSet::new();
        let hit = |ix: Ix, matched: &str, column: Option<String>, snippet: Option<String>| {
            let n = &nodes[ix as usize];
            SearchHit {
                unique_id: n.unique_id.clone(),
                name: n.name.clone(),
                resource_type: n.resource_type.clone(),
                path: n.path.clone(),
                matched: matched.into(),
                column,
                snippet,
                parent: None,
                run_id: None,
                started_at: None,
            }
        };
        let by_name_len = |a: &&Entry, b: &&Entry| {
            a.name
                .len()
                .cmp(&b.name.len())
                .then_with(|| a.name.cmp(&b.name))
        };

        // 1. exact, then prefix
        let mut exact: Vec<&Entry> = self.entries.iter().filter(|e| e.name == q).collect();
        let mut prefix: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.name != q && e.name.starts_with(&q))
            .collect();
        exact.sort_by(by_name_len);
        prefix.sort_by(by_name_len);
        for e in exact.into_iter().chain(prefix) {
            named.insert(e.ix);
            hits.push(hit(e.ix, "name", None, None));
        }

        // 2. fuzzy name
        if hits.len() < limit {
            let mut matcher = Matcher::new(Config::DEFAULT);
            let pattern = Pattern::parse(&q, CaseMatching::Ignore, Normalization::Smart);
            let mut buf = Vec::new();
            let mut fuzzy: Vec<(u32, &Entry)> = self
                .entries
                .iter()
                .filter(|e| !named.contains(&e.ix))
                .filter_map(|e| {
                    pattern
                        .score(Utf32Str::new(&e.name, &mut buf), &mut matcher)
                        .map(|s| (s, e))
                })
                .collect();
            fuzzy.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| by_name_len(&a.1, &b.1)));
            for (_, e) in fuzzy.into_iter().take(limit.saturating_sub(hits.len())) {
                named.insert(e.ix);
                hits.push(hit(e.ix, "name", None, None));
            }
        }

        // 3. tests and macros by name, after every model match: exact and prefix here, other
        // matches after columns
        let (lead, rest) = self.secondary_hits(&q);
        let room = limit.saturating_sub(hits.len());
        hits.extend(lead.into_iter().take(room));

        // 4. column name (prefix matches before substring matches)
        if hits.len() < limit {
            let mut cols: Vec<(bool, usize, Ix, usize)> = Vec::new();
            for e in &self.entries {
                for (ci, (cname, _)) in e.columns.iter().enumerate() {
                    if let Some(pos) = cname.find(&q) {
                        cols.push((pos != 0, cname.len(), e.ix, ci));
                    }
                }
            }
            cols.sort();
            for (_, _, ix, ci) in cols.into_iter().take(limit.saturating_sub(hits.len())) {
                let c = &nodes[ix as usize].columns[ci];
                let snippet = (!c.description.is_empty()).then(|| truncate(&c.description, 100));
                hits.push(hit(ix, "column", Some(c.name.clone()), snippet));
            }
        }

        // 5. tests and macros whose name contains the query
        let room = limit.saturating_sub(hits.len());
        hits.extend(rest.into_iter().take(room));

        // 6. description substring (node, then column descriptions)
        if hits.len() < limit {
            for e in &self.entries {
                if hits.len() >= limit {
                    break;
                }
                let n = &nodes[e.ix as usize];
                if let Some(pos) = e.description.find(&q) {
                    hits.push(hit(
                        e.ix,
                        "description",
                        None,
                        Some(snippet(&n.description, &e.description, pos, q.len())),
                    ));
                    continue;
                }
                for (ci, (_, cdesc)) in e.columns.iter().enumerate() {
                    if let Some(pos) = cdesc.find(&q) {
                        let c = &n.columns[ci];
                        hits.push(hit(
                            e.ix,
                            "description",
                            Some(c.name.clone()),
                            Some(snippet(&c.description, cdesc, pos, q.len())),
                        ));
                        break;
                    }
                }
            }
        }
        hits.truncate(limit);
        hits
    }
}

/// Runs matching a query: `#12` is that run alone; other text matches the command (a bare `12`
/// only where a command contains it), newest first, at most `limit`.
pub fn match_runs(runs: &[RunSummary], query: &str, limit: usize) -> Vec<SearchHit> {
    let q = query.trim().to_lowercase();
    let q = q.strip_prefix("dbt ").unwrap_or(&q).trim();
    if q.is_empty() {
        return vec![];
    }
    let hit = |r: &RunSummary, matched: &str| SearchHit {
        unique_id: format!("run:{}", r.id),
        name: format!("#{}", r.id),
        resource_type: "run".into(),
        path: Some(r.command.clone()),
        matched: matched.into(),
        column: None,
        snippet: Some(r.status.clone()),
        parent: None,
        run_id: Some(r.id),
        started_at: r.started_at.clone(),
    };
    if let Some(id) = q.strip_prefix('#') {
        let Ok(id) = id.parse::<i64>() else {
            return vec![];
        };
        return runs
            .iter()
            .filter(|r| r.id == id)
            .map(|r| hit(r, "id"))
            .collect();
    }
    let mut found: Vec<&RunSummary> = runs
        .iter()
        .filter(|r| r.command.to_lowercase().contains(q))
        .collect();
    // newest first; runs not started yet (queued) lead, as in the run list
    found.sort_by(|a, b| match (&a.started_at, &b.started_at) {
        (None, None) => b.id.cmp(&a.id),
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => y.cmp(x).then(b.id.cmp(&a.id)),
    });
    found
        .into_iter()
        .take(limit)
        .map(|r| hit(r, "command"))
        .collect()
}

/// Some context around a match. `lower` is `original` lowercased; positions are in `lower`.
fn snippet(original: &str, lower: &str, pos: usize, len: usize) -> String {
    // Lowercasing can change byte lengths for some scripts; fall back to the start then.
    let text = if lower.len() == original.len() {
        original
    } else {
        lower
    };
    let start = floor_char(text, pos.saturating_sub(40));
    let end = floor_char(text, (pos + len + 60).min(text.len()));
    let mut s = text[start..end].trim().to_string();
    if start > 0 {
        s = format!("...{s}");
    }
    if end < text.len() {
        s.push_str("...");
    }
    s
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::super::testutil::fixture_index;

    #[test]
    fn ranks_name_over_column_over_description() {
        let ix = fixture_index();
        let hits = ix.search("orders", 50);
        assert_eq!(hits[0].name, "orders");
        assert_eq!(hits[0].matched, "name");
        assert!(hits
            .iter()
            .any(|h| h.name == "stg_orders" && h.matched == "name"));
        // exact > prefix > fuzzy model names, and only then tests: every resource name match
        // (stg_orders is a fuzzy one) ranks above the first test
        let is_secondary = |t: &str| matches!(t, "test" | "unit_test" | "macro");
        let first_test = hits
            .iter()
            .position(|h| is_secondary(&h.resource_type))
            .unwrap();
        let last_model = hits
            .iter()
            .rposition(|h| h.matched == "name" && !is_secondary(&h.resource_type))
            .unwrap();
        assert!(last_model < first_test, "{hits:#?}");
        let stg = hits.iter().position(|h| h.name == "stg_orders").unwrap();
        assert!(stg < first_test);

        let hits = ix.search("revenue", 50);
        assert_eq!(hits[0].matched, "column");
        assert_eq!(hits[0].column.as_deref(), Some("revenue"));

        let hits = ix.search("fulfilment", 50);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].matched, "description");
        assert_eq!(hits[0].column.as_deref(), Some("status"));
        assert!(hits[0].snippet.as_deref().unwrap().contains("Fulfilment"));

        let hits = ix.search("payment provider", 50);
        assert_eq!(hits[0].name, "raw_payments");
        assert_eq!(hits[0].matched, "description");

        // fuzzy
        let hits = ix.search("stgpay", 50);
        assert_eq!(hits[0].name, "stg_payments");
        assert!(ix.search("", 50).is_empty());
    }

    #[test]
    fn finds_tests_with_the_node_they_check() {
        let ix = fixture_index();
        let hits = ix.search("not_null_stg_orders", 50);
        let t = &hits[0];
        assert_eq!(t.resource_type, "test");
        assert_eq!(t.name, "not_null_stg_orders_order_id");
        assert_eq!(t.parent.as_deref(), Some("model.loupe_fixture.stg_orders"));
        assert_eq!(t.column.as_deref(), Some("order_id"));
        // the node page uses the same attachment to send a test to its node's Tests section
        assert_eq!(
            ix.test_of(&t.unique_id).map(|n| n.unique_id.as_str()),
            t.parent.as_deref()
        );
        assert!(ix.test_of("model.loupe_fixture.stg_orders").is_none());

        let hits = ix.search("test_orders_revenue", 50);
        assert_eq!(hits[0].resource_type, "unit_test");
        assert_eq!(
            hits[0].parent.as_deref(),
            Some("model.loupe_fixture.orders")
        );
    }

    #[test]
    fn finds_macros_by_name() {
        use super::super::macros::MacroInfo;
        use super::SearchIndex;
        use crate::types::MacroOrigin;
        let ix = fixture_index();
        let mo = |name: &str, origin: MacroOrigin| MacroInfo {
            unique_id: format!("macro.loupe_fixture.{name}"),
            name: name.into(),
            package_name: "loupe_fixture".into(),
            origin,
            path: Some(format!("macros/{name}.sql")),
            folder: "Project".into(),
            description: String::new(),
            arguments: vec![],
            sql: String::new(),
            calls: vec![],
        };
        let m = |name: &str| mo(name, MacroOrigin::Project);
        let s = SearchIndex::new(
            &ix.nodes,
            &[
                m("cents_to_dollars"),
                m("grant_select"),
                mo("orders_helper", MacroOrigin::Package),
                mo("date_trunc", MacroOrigin::Dbt),
            ],
        );
        // dbt's built-ins are not searched
        assert!(s
            .search(&ix.nodes, "date", 50)
            .iter()
            .all(|h| h.resource_type != "macro"));
        // a package macro whose name starts with the query still ranks below the models
        let hits = s.search(&ix.nodes, "orders", 50);
        let mac = hits.iter().position(|h| h.name == "orders_helper").unwrap();
        let stg = hits.iter().position(|h| h.name == "stg_orders").unwrap();
        assert!(stg < mac);
        let hits = s.search(&ix.nodes, "cents", 50);
        assert_eq!(hits[0].resource_type, "macro");
        assert_eq!(hits[0].unique_id, "macro.loupe_fixture.cents_to_dollars");
        assert_eq!(
            hits[0].path.as_deref(),
            Some("loupe_fixture/macros/cents_to_dollars.sql")
        );
        // contains, not only prefix
        assert!(s
            .search(&ix.nodes, "select", 50)
            .iter()
            .any(|h| h.name == "grant_select"));
    }

    #[test]
    fn matches_runs_by_id_and_command() {
        use super::match_runs;
        use crate::types::RunSummary;
        let run = |id: i64, command: &str| RunSummary {
            id,
            change_build: None,
            project_id: 1,
            command: command.into(),
            target: None,
            deferred: false,
            status: "success".into(),
            started_at: None,
            finished_at: None,
            counts: Default::default(),
            total: None,
            source: "local".into(),
            git_sha: None,
            git_branch: None,
            first_failure: None,
        };
        let at = |mut r: RunSummary, t: &str| {
            r.started_at = Some(t.into());
            r
        };
        // given out of order: matches come back newest first, with their start time
        let runs = [
            at(run(1, "build"), "2026-12-01T10:00:00Z"),
            at(run(12, "build -s +orders"), "2026-12-12T10:00:00Z"),
            at(run(3, "test"), "2026-12-05T10:00:00Z"),
        ];
        let hits = match_runs(&runs, "#12", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].run_id, Some(12));
        assert_eq!(hits[0].name, "#12");
        assert_eq!(hits[0].resource_type, "run");
        // ruling 9: a run id needs its #
        assert_eq!(match_runs(&runs, "#3", 5)[0].run_id, Some(3));
        assert!(match_runs(&runs, "3", 5).is_empty());
        assert!(match_runs(&runs, "#99", 5).is_empty());
        assert!(match_runs(&runs, "#build", 5).is_empty());

        let hits = match_runs(&runs, "dbt build", 5);
        assert_eq!(
            hits.iter().map(|h| h.run_id.unwrap()).collect::<Vec<_>>(),
            [12, 1]
        );
        assert_eq!(hits[0].matched, "command");
        assert_eq!(hits[0].started_at.as_deref(), Some("2026-12-12T10:00:00Z"));
        assert_eq!(match_runs(&runs, "build", 1).len(), 1);
        assert!(match_runs(&runs, "  ", 5).is_empty());
    }
}
