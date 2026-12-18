//! Model lineage neighbourhoods (spec §6.1), column lineage (§6.3) and the critical path
//! of a run (ruling 13).

use super::{Index, Ix};
use crate::dbt::state::STOPPED;
use crate::types::{
    ColumnConsumer, ColumnEdge, ColumnLineage, GraphNode, Lineage, NodeResult, TestCounts,
};
use crate::util::parse_ts;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

impl Index {
    fn column_consumer(&self, id: &str, column: &str) -> ColumnConsumer {
        let mut out = ColumnConsumer {
            node: id.into(),
            column: column.into(),
            tests: vec![],
            exposures: vec![],
        };
        if let Some(ix) = self.ix(id) {
            let model = self.node(ix);
            for &i in &model.tests {
                let t = self.node(i);
                if t.test_attached == Some(ix)
                    && t.test_column
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(column))
                {
                    out.tests.push(t.unique_id.clone());
                }
            }
            for &i in &model.children {
                let child = self.node(i);
                if child.resource_type == "exposure" {
                    out.exposures.push(child.unique_id.clone());
                }
            }
        }
        out
    }

    /// Nodes that depend on this one, as unique ids.
    pub fn child_ids(&self, unique_id: &str) -> Vec<String> {
        self.get(unique_id)
            .map(|n| {
                n.children
                    .iter()
                    .map(|&c| self.node(c).unique_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Distinct models downstream of a node, at any depth.
    pub fn downstream_models(&self, ix: Ix) -> u32 {
        let mut seen: HashSet<Ix> = HashSet::new();
        let mut q: VecDeque<Ix> = VecDeque::from([ix]);
        while let Some(x) = q.pop_front() {
            for &c in &self.node(x).children {
                if seen.insert(c) {
                    q.push_back(c);
                }
            }
        }
        seen.iter()
            .filter(|&&c| self.node(c).resource_type == "model")
            .count() as u32
    }

    /// How a node's attached tests did in their latest results (the tests lens).
    pub fn test_counts(&self, ix: Ix, status: impl Fn(&str) -> Option<String>) -> TestCounts {
        let mut c = TestCounts::default();
        for &t in &self.node(ix).tests {
            c.total += 1;
            if let Some(s) = status(&self.node(t).unique_id) {
                c.run += 1;
                if matches!(s.as_str(), "fail" | "error" | "runtime error") {
                    c.failing += 1;
                }
            }
        }
        c
    }

    /// The nodes of a resolved selector and the edges between them, tests left out. A node
    /// with a neighbour outside the set says so in its hidden flags.
    pub fn subgraph(&self, ids: &[String], status: impl Fn(&str) -> Option<String>) -> Lineage {
        let set: HashSet<Ix> = ids
            .iter()
            .filter_map(|u| self.ix(u))
            .filter(|&i| !self.node(i).is_test())
            .collect();
        let mut order: Vec<Ix> = set.iter().copied().collect();
        order.sort_unstable();
        let mut edges = Vec::new();
        let nodes = order
            .iter()
            .map(|&i| {
                let n = self.node(i);
                let mut hidden_parents = false;
                for &p in &n.parents {
                    if set.contains(&p) {
                        edges.push((self.node(p).unique_id.clone(), n.unique_id.clone()));
                    } else if !self.node(p).is_test() {
                        hidden_parents = true;
                    }
                }
                let hidden_children = n
                    .children
                    .iter()
                    .any(|&c| !set.contains(&c) && !self.node(c).is_test());
                GraphNode {
                    unique_id: n.unique_id.clone(),
                    name: n.name.clone(),
                    resource_type: n.resource_type.clone(),
                    materialized: n.materialized.clone(),
                    status: status(&n.unique_id),
                    layer: n.layer.to_string(),
                    has_hidden_parents: hidden_parents,
                    has_hidden_children: hidden_children,
                    columns: n.columns.iter().map(|c| c.name.clone()).collect(),
                    score_failing: None,
                    tests: self.test_counts(i, &status),
                }
            })
            .collect();
        Lineage { nodes, edges }
    }

    /// `up+node+down`, tests excluded. Edges are every parent/child pair inside the set.
    pub fn lineage(
        &self,
        unique_id: &str,
        up: u32,
        down: u32,
        status: impl Fn(&str) -> Option<String>,
    ) -> Option<Lineage> {
        let start = self.ix(unique_id)?;
        let mut order: Vec<Ix> = vec![start];
        let mut seen: HashSet<Ix> = HashSet::from([start]);
        for (depth, upward) in [(up, true), (down, false)] {
            let mut frontier = vec![start];
            for _ in 0..depth {
                let mut next = Vec::new();
                for &n in &frontier {
                    let node = self.node(n);
                    let neigh = if upward {
                        &node.parents
                    } else {
                        &node.children
                    };
                    for &m in neigh {
                        if !self.node(m).is_test() && seen.insert(m) {
                            order.push(m);
                            next.push(m);
                        }
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
            }
        }
        let mut edges = Vec::new();
        let nodes = order
            .iter()
            .map(|&i| {
                let n = self.node(i);
                let mut hidden_parents = false;
                for &p in &n.parents {
                    if seen.contains(&p) {
                        edges.push((self.node(p).unique_id.clone(), n.unique_id.clone()));
                    } else if !self.node(p).is_test() {
                        hidden_parents = true;
                    }
                }
                let hidden_children = n
                    .children
                    .iter()
                    .any(|&c| !seen.contains(&c) && !self.node(c).is_test());
                GraphNode {
                    unique_id: n.unique_id.clone(),
                    name: n.name.clone(),
                    resource_type: n.resource_type.clone(),
                    materialized: n.materialized.clone(),
                    status: status(&n.unique_id),
                    layer: n.layer.to_string(),
                    has_hidden_parents: hidden_parents,
                    has_hidden_children: hidden_children,
                    columns: n.columns.iter().map(|c| c.name.clone()).collect(),
                    score_failing: None,
                    tests: self.test_counts(i, &status),
                }
            })
            .collect();
        Some(Lineage { nodes, edges })
    }

    /// Transitive column lineage both ways from (node, column), from dbt.column_lineage.parquet.
    pub fn column_lineage(
        &self,
        unique_id: &str,
        column: &str,
        dbt_flavour: &str,
    ) -> ColumnLineage {
        if self.column_lineage.is_empty() {
            let reason = if dbt_flavour == "full" {
                "No column lineage yet. Use Refresh lineage to compute it with dbt's static analysis."
            } else {
                "Column lineage needs full dbt. dbt-oss does not include the static analysis engine, so it \
                 writes no column lineage. Full dbt is free to use locally: run `dbt system upgrade-distribution` \
                 in the project's environment, then use Refresh lineage."
            };
            return ColumnLineage {
                consumers: vec![self.column_consumer(unique_id, column)],
                available: false,
                reason: Some(reason.into()),
                edges: vec![],
                failed_run: None,
                error: None,
            };
        }
        let key = |n: &str, c: &str| (n.to_string(), c.to_ascii_lowercase());
        let mut by_child: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_parent: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, e) in self.column_lineage.iter().enumerate() {
            by_child
                .entry(key(&e.child_node, &e.child_column))
                .or_default()
                .push(i);
            by_parent
                .entry(key(&e.parent_node, &e.parent_column))
                .or_default()
                .push(i);
        }
        let mut picked: Vec<usize> = Vec::new();
        let mut used: HashSet<usize> = HashSet::new();
        let mut consumers = vec![];
        for upward in [true, false] {
            let mut queue = VecDeque::from([key(unique_id, column)]);
            let mut visited = HashSet::new();
            while let Some(k) = queue.pop_front() {
                if !visited.insert(k.clone()) {
                    continue;
                }
                if !upward {
                    consumers.push(self.column_consumer(&k.0, &k.1));
                }
                let map = if upward { &by_child } else { &by_parent };
                for &i in map.get(&k).into_iter().flatten() {
                    let e = &self.column_lineage[i];
                    if used.insert(i) {
                        picked.push(i);
                    }
                    queue.push_back(if upward {
                        key(&e.parent_node, &e.parent_column)
                    } else {
                        key(&e.child_node, &e.child_column)
                    });
                }
            }
        }
        ColumnLineage {
            consumers,
            available: true,
            reason: None,
            edges: picked
                .into_iter()
                .map(|i| self.column_lineage[i].clone())
                .collect::<Vec<ColumnEdge>>(),
            failed_run: None,
            error: None,
        }
    }

    /// depends_on of a node, as unique ids.
    pub fn parent_ids(&self, unique_id: &str) -> Vec<String> {
        self.get(unique_id)
            .map(|n| {
                n.parents
                    .iter()
                    .map(|&p| self.node(p).unique_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Per errored or failed model, snapshot or seed of a run: the run's skipped nodes downstream of
/// it in the DAG, sorted. Warnings skip nothing, and tests have no dependents. Nodes relabelled
/// skipped because the run was cancelled or crashed don't count. The walk goes through nodes
/// outside the run too, since a skip can reach past an unselected node. Nodes with none are left
/// out.
pub fn skipped_downstream(
    results: &[NodeResult],
    children: impl Fn(&str) -> Vec<String>,
) -> BTreeMap<String, Vec<String>> {
    let skipped: HashSet<&str> = results
        .iter()
        .filter(|r| r.status == "skipped" && r.message.as_deref() != Some(STOPPED))
        .map(|r| r.unique_id.as_str())
        .collect();
    let mut out = BTreeMap::new();
    if skipped.is_empty() {
        return out;
    }
    for r in results.iter().filter(|r| {
        matches!(r.status.as_str(), "error" | "fail" | "runtime error")
            && matches!(r.resource_type.as_str(), "model" | "snapshot" | "seed")
    }) {
        let mut seen: HashSet<String> = HashSet::from([r.unique_id.clone()]);
        let mut queue: VecDeque<String> = VecDeque::from([r.unique_id.clone()]);
        let mut hit: Vec<String> = Vec::new();
        while let Some(cur) = queue.pop_front() {
            for c in children(&cur) {
                if seen.insert(c.clone()) {
                    if skipped.contains(c.as_str()) {
                        hit.push(c.clone());
                    }
                    queue.push_back(c);
                }
            }
        }
        if !hit.is_empty() {
            hit.sort();
            out.insert(r.unique_id.clone(), hit);
        }
    }
    out
}

/// Start at the node that finished last, then keep stepping to its in-run parent that finished
/// last. Returned root first.
pub fn critical_path(results: &[NodeResult], parents: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let done: HashMap<&str, chrono::DateTime<chrono::Utc>> = results
        .iter()
        .filter_map(|r| Some((r.unique_id.as_str(), parse_ts(r.completed_at.as_deref()?)?)))
        .collect();
    let Some((mut cur, _)) = done
        .iter()
        .max_by_key(|(id, t)| (**t, std::cmp::Reverse(**id)))
        .map(|(k, v)| (k.to_string(), *v))
    else {
        return vec![];
    };
    let mut path = vec![cur.clone()];
    let mut seen = HashSet::from([cur.clone()]);
    loop {
        let next = parents(&cur)
            .into_iter()
            .filter_map(|p| done.get(p.as_str()).map(|t| (p, *t)))
            .filter(|(p, _)| !seen.contains(p))
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
        match next {
            Some((p, _)) => {
                seen.insert(p.clone());
                path.push(p.clone());
                cur = p;
            }
            None => break,
        }
    }
    path.reverse();
    path
}

#[cfg(test)]
mod tests {
    use super::super::testutil::fixture_index;
    use super::*;
    use crate::artifacts::parquet::write_column_lineage;

    fn ids(l: &Lineage) -> Vec<String> {
        let mut v: Vec<_> = l.nodes.iter().map(|n| n.name.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn neighbourhood_and_hidden_flags() {
        let ix = fixture_index();
        let l = ix
            .lineage("model.loupe_fixture.orders", 2, 2, |_| None)
            .unwrap();
        assert_eq!(
            ids(&l),
            vec![
                "orders",
                "raw_orders",
                "raw_payments",
                "stg_orders",
                "stg_payments"
            ]
        );
        assert!(l
            .nodes
            .iter()
            .all(|n| !n.has_hidden_parents && !n.has_hidden_children));
        assert_eq!(l.edges.len(), 4);

        let l = ix
            .lineage("model.loupe_fixture.orders", 1, 0, |_| None)
            .unwrap();
        assert_eq!(ids(&l), vec!["orders", "stg_orders", "stg_payments"]);
        let stg = l.nodes.iter().find(|n| n.name == "stg_orders").unwrap();
        assert!(stg.has_hidden_parents);
        assert!(
            !stg.has_hidden_children,
            "tests don't count as hidden children"
        );

        let l = ix
            .lineage("seed.loupe_fixture.raw_orders", 0, 1, |_| {
                Some("success".into())
            })
            .unwrap();
        assert_eq!(ids(&l), vec!["raw_orders", "stg_orders"]);
        assert!(
            l.nodes
                .iter()
                .find(|n| n.name == "stg_orders")
                .unwrap()
                .has_hidden_children
        );
        assert_eq!(l.nodes[0].status.as_deref(), Some("success"));
    }

    #[test]
    fn unbounded_depth_walks_all_upstream() {
        // the lineage view's "Trace to sources" asks for u32::MAX levels
        let ix = fixture_index();
        let l = ix
            .lineage("model.loupe_fixture.orders", u32::MAX, 0, |_| None)
            .unwrap();
        assert_eq!(
            ids(&l),
            vec![
                "orders",
                "raw_orders",
                "raw_payments",
                "stg_orders",
                "stg_payments"
            ]
        );
        assert!(l.nodes.iter().all(|n| !n.has_hidden_parents));
    }

    #[test]
    fn impact_follows_only_downstream_columns_and_matches_attached_tests() {
        let mut ix = fixture_index();
        let start = "model.loupe_fixture.stg_orders";
        let end = "model.loupe_fixture.orders";
        assert_eq!(
            ix.column_lineage(start, "ORDER_ID", "oss").consumers[0]
                .tests
                .len(),
            2
        );
        let edge = |a: &str, b: &str| ColumnEdge {
            parent_node: a.into(),
            child_node: b.into(),
            parent_column: "order_id".into(),
            child_column: "order_id".into(),
            evolution: "rename".into(),
        };
        ix.column_lineage = vec![
            edge("seed.p.source", start),
            edge(start, end),
            edge(start, end),
        ];
        let cl = ix.column_lineage(start, "ORDER_ID", "full");
        assert_eq!(cl.consumers.len(), 2);
        assert_eq!(cl.consumers[1].node, end);
        assert_eq!(cl.consumers[1].tests.len(), 2);
    }

    #[test]
    fn column_lineage_transitive_both_ways() {
        let mut ix = fixture_index();
        let empty = ix.column_lineage("model.loupe_fixture.orders", "order_id", "oss");
        assert!(!empty.available);
        assert!(empty
            .reason
            .unwrap()
            .starts_with("Column lineage needs full dbt"));

        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("cl.parquet");
        write_column_lineage(
            &p,
            &[
                ("seed.x.raw", "id", "model.x.stg", "order_id", "Rename"),
                (
                    "model.x.stg",
                    "order_id",
                    "model.x.orders",
                    "order_id",
                    "Passthrough",
                ),
                (
                    "model.x.orders",
                    "order_id",
                    "model.x.report",
                    "oid",
                    "Rename",
                ),
                (
                    "model.x.other",
                    "y",
                    "model.x.report",
                    "y",
                    "Transformation",
                ),
            ],
        );
        ix.column_lineage = crate::artifacts::parquet::read_column_lineage(&p).unwrap();
        let cl = ix.column_lineage("model.x.orders", "ORDER_ID", "full");
        assert!(cl.available);
        assert_eq!(cl.edges.len(), 3);
        assert!(cl.edges.iter().all(|e| e.parent_node != "model.x.other"));
    }

    #[test]
    fn critical_path_follows_latest_parent() {
        let r = |id: &str, end: &str| NodeResult {
            unique_id: id.into(),
            name: id.into(),
            resource_type: "model".into(),
            status: "success".into(),
            thread: None,
            started_at: None,
            completed_at: Some(format!("2026-12-10T10:00:{end}Z")),
            execution_time: None,
            message: None,
            failures: None,
        };
        let results = vec![
            r("a", "01"),
            r("b", "05"),
            r("c", "03"),
            r("d", "09"),
            r("e", "10"),
        ];
        let parents = |id: &str| -> Vec<String> {
            match id {
                "d" => vec!["b".into(), "c".into()],
                "b" => vec!["a".into()],
                "c" => vec!["a".into()],
                _ => vec![],
            }
        };
        // e finished last but has no parents
        assert_eq!(critical_path(&results, parents), vec!["e"]);
        let results: Vec<_> = results.into_iter().filter(|r| r.unique_id != "e").collect();
        assert_eq!(critical_path(&results, parents), vec!["a", "b", "d"]);
    }

    #[test]
    fn skipped_downstream_counts_skips_below_failed_models() {
        let r = |id: &str, status: &str| NodeResult {
            unique_id: id.into(),
            name: id.rsplit('.').next().unwrap().into(),
            resource_type: id.split('.').next().unwrap().into(),
            status: status.into(),
            thread: None,
            started_at: None,
            completed_at: None,
            execution_time: None,
            message: None,
            failures: None,
        };
        // stg_orders (success) -> fct_orders (error) -> dim_customers (skipped)
        //                                           -> ephemeral int_x (not run) -> rpt (skipped)
        //   tests on fct_orders and dim_customers are skipped; tests have no dependents.
        // stg_payments (warn) -> int_pay (success): a warning skips nothing.
        // snap (error, snapshot) -> snap_report (skipped).
        // late (skipped by a cancel) hangs below fct_orders but doesn't count.
        let mut stopped = r("model.j.late", "skipped");
        stopped.message = Some(STOPPED.into());
        let results = vec![
            r("model.j.stg_orders", "success"),
            r("model.j.fct_orders", "error"),
            r("model.j.dim_customers", "skipped"),
            r("model.j.rpt", "skipped"),
            r("test.j.unique_fct_orders_id", "skipped"),
            r("test.j.not_null_dim_customers_id", "skipped"),
            r("model.j.stg_payments", "warn"),
            r("model.j.int_pay", "success"),
            r("test.j.accepted_values_stg_payments", "fail"),
            r("snapshot.j.snap", "error"),
            r("model.j.snap_report", "skipped"),
            stopped,
        ];
        let children = |id: &str| -> Vec<String> {
            let v: &[&str] = match id {
                "model.j.stg_orders" => &["model.j.fct_orders"],
                "model.j.fct_orders" => &[
                    "model.j.dim_customers",
                    "model.j.int_x",
                    "test.j.unique_fct_orders_id",
                    "model.j.late",
                ],
                "model.j.int_x" => &["model.j.rpt"],
                "model.j.dim_customers" => &["test.j.not_null_dim_customers_id"],
                "model.j.stg_payments" => {
                    &["model.j.int_pay", "test.j.accepted_values_stg_payments"]
                }
                "snapshot.j.snap" => &["model.j.snap_report"],
                _ => &[],
            };
            v.iter().map(|s| s.to_string()).collect()
        };
        let got = skipped_downstream(&results, children);
        assert_eq!(
            got["model.j.fct_orders"],
            [
                "model.j.dim_customers",
                "model.j.rpt",
                "test.j.not_null_dim_customers_id",
                "test.j.unique_fct_orders_id",
            ]
        );
        assert_eq!(got["snapshot.j.snap"], ["model.j.snap_report"]);
        assert_eq!(
            got.get("model.j.stg_payments"),
            None,
            "warnings skip nothing"
        );
        assert_eq!(got.get("test.j.accepted_values_stg_payments"), None);
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn skipped_downstream_on_the_fixture_graph() {
        let ix = fixture_index();
        let r = |id: &str, status: &str| NodeResult {
            unique_id: id.into(),
            name: id.into(),
            resource_type: "model".into(),
            status: status.into(),
            thread: None,
            started_at: None,
            completed_at: None,
            execution_time: None,
            message: None,
            failures: None,
        };
        let results = vec![
            r("model.loupe_fixture.stg_orders", "error"),
            r("model.loupe_fixture.orders", "skipped"),
        ];
        let got = skipped_downstream(&results, |u| ix.child_ids(u));
        assert_eq!(
            got["model.loupe_fixture.stg_orders"],
            ["model.loupe_fixture.orders"]
        );
    }
}
