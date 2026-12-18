//! Evidence and estimates for the optional build plan in Changes.
use super::compute::{self, SlimManifest};
use crate::dbt::runner;
use crate::types::*;
use serde_json::Value;
use std::collections::{hash_map::DefaultHasher, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::Path;

type Signatures = HashMap<String, u64>;

pub(crate) fn local_hasher(n: &Value) -> DefaultHasher {
    let mut h = DefaultHasher::new();
    if n["constraints"].as_array().is_some_and(|c| !c.is_empty()) {
        n["constraints"].hash(&mut h);
    }
    for key in [
        "raw_code",
        "raw_sql",
        "macro_sql",
        "checksum",
        "config",
        "columns",
        "database",
        "schema",
        "alias",
        "identifier",
        "test_metadata",
    ] {
        n[key].hash(&mut h);
    }
    h
}

// Only compare definition fields. Compiled SQL, timestamps and other invocation-specific
// values would invalidate a model on every parse. Include upstream definitions transitively.
pub(crate) fn signatures(m: &Value) -> Signatures {
    let nodes: HashMap<_, _> = ["nodes", "sources", "macros"]
        .iter()
        .filter_map(|k| m[k].as_object())
        .flatten()
        .map(|(id, node)| (id.as_str(), node))
        .collect();
    let mut result = Signatures::new();
    let mut pending = HashMap::new();
    let mut dependencies = HashMap::new();
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut queue = VecDeque::new();
    for (&id, n) in &nodes {
        let mut deps: Vec<_> = ["nodes", "macros"]
            .iter()
            .filter_map(|k| n["depends_on"][k].as_array())
            .flatten()
            .filter_map(Value::as_str)
            // dbt adds this built-in helper during compilation of generic tests.
            // A subsequent dbt ls can omit it or emit dependencies in another order.
            .filter(|dep| !(id.starts_with("test.") && *dep == "macro.dbt.get_where_subquery"))
            .collect();
        deps.sort_unstable();
        deps.dedup();
        if deps.is_empty() {
            queue.push_back(id);
        }
        for dep in &deps {
            children.entry(dep).or_default().push(id);
        }
        pending.insert(id, deps.len());
        dependencies.insert(id, deps);
    }
    // dbt ls/parse may flatten nested macros onto a model, while build lists
    // just the direct calls. Hash a helper once through its caller in both cases.
    let mut helpers: HashMap<&str, HashSet<&str>> = HashMap::new();
    while let Some(id) = queue.pop_front() {
        let n = nodes[id];
        let mut h = local_hasher(n);
        let deps = &dependencies[id];
        let mut indirect = HashSet::new();
        for dep in deps {
            if let Some(nested) = helpers.get(dep) {
                indirect.extend(nested.iter().copied());
            }
        }
        for &dep in deps {
            if indirect.contains(dep) {
                continue;
            }
            dep.hash(&mut h);
            result[dep].hash(&mut h);
        }
        if id.starts_with("macro.") {
            indirect.extend(deps.iter().copied().filter(|d| d.starts_with("macro.")));
            helpers.insert(id, indirect);
        }
        result.insert(id.to_owned(), h.finish());
        for child in children.get(id).into_iter().flatten() {
            let count = pending.get_mut(child).unwrap();
            *count -= 1;
            if *count == 0 {
                queue.push_back(child);
            }
        }
    }
    result
}

// A build may discover extra macro calls at runtime. Compare the definition
// of every macro reachable on either side, not which invocation found the edge.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Entry {
    tests: Vec<String>,
    local: u64,
    parents: Vec<String>,
    macros: Vec<String>,
}
pub type Evidence = HashMap<String, Entry>;

pub fn evidence(m: &Value) -> Evidence {
    ["nodes", "sources", "macros"]
        .iter()
        .filter_map(|k| m[k].as_object())
        .flatten()
        .map(|(id, n)| {
            let edges = |key: &str| {
                let mut ids: Vec<_> = n["depends_on"][key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                ids
            };
            (
                id.clone(),
                Entry {
                    tests: m["child_map"][id]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|t| {
                            t.starts_with("test.")
                                && m["nodes"][*t]["attached_node"]
                                    .as_str()
                                    .is_none_or(|owner| owner == id)
                        })
                        .map(str::to_owned)
                        .collect(),
                    local: local_hasher(n).finish(),
                    parents: edges("nodes"),
                    macros: edges("macros"),
                },
            )
        })
        .collect()
}

pub fn causes(old: &Evidence, new: &Evidence, ids: &[&str]) -> Option<Vec<String>> {
    let mut pending = ids.to_vec();
    let mut seen = HashSet::new();
    let mut changes = vec![];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let (Some(a), Some(b)) = (old.get(id), new.get(id)) else {
            if old.contains_key(id) || new.contains_key(id) {
                changes.push(id.to_owned());
                continue;
            }
            return None;
        };
        if a.local != b.local || a.parents != b.parents {
            changes.push(id.to_owned());
        }
        for edges in [&a.parents, &b.parents, &a.macros, &b.macros] {
            pending.extend(edges.iter().map(String::as_str));
        }
    }
    changes.sort_by_key(|id| (id != ids[0], id.clone()));
    Some(changes)
}

pub fn read(path: &Path, invocation: Option<&str>) -> Option<Evidence> {
    let m: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if invocation.is_some() && m["metadata"]["invocation_id"].as_str() != invocation {
        return None;
    }
    Some(evidence(&m))
}

// Store only compact fingerprints alongside the existing, pruned run snapshot.
pub fn record(dir: &Path, invocation: &str) -> Option<Evidence> {
    let data = read(&dir.join("manifest.json"), Some(invocation))?;
    if let Ok(bytes) = serde_json::to_vec(&(invocation, &data)) {
        let _ = std::fs::write(dir.join("definitions-v3.json"), bytes);
    }
    Some(data)
}

// Rebuild old or missing fingerprints from the run's invocation-matched copy.
// Never substitute the project's current manifest for historical evidence.
pub fn saved_signatures(dir: &Path, invocation: &str) -> Option<Evidence> {
    if let Some((inv, data)) = std::fs::read(dir.join("definitions-v3.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<(String, Evidence)>(&bytes).ok())
    {
        if inv == invocation {
            return Some(data);
        }
    }
    record(dir, invocation)
}

#[derive(Default)]
pub struct History {
    target: Option<String>,
    latest: HashMap<String, (RunId, String)>,
    times: HashMap<String, Vec<f64>>,
    invocations: HashMap<RunId, String>,
}

pub fn history(
    c: &rusqlite::Connection,
    pid: ProjectId,
    target: Option<String>,
) -> rusqlite::Result<History> {
    let mut stmt = c.prepare(
        "SELECT r.id,r.invocation_id,n.unique_id,n.status,n.execution_time, r.command
        FROM (SELECT id, invocation_id, command FROM runs WHERE project_id=?1 AND source='local'
        AND target=?2 AND finished_at IS NOT NULL ORDER BY id DESC LIMIT 20) r
        JOIN node_results n ON n.run_id=r.id ORDER BY r.id DESC",
    )?;
    let mut rows = stmt.query(rusqlite::params![pid, target])?;
    let mut h = History {
        target,
        ..Default::default()
    };
    let mut eligible = HashMap::new();
    while let Some(row) = rows.next()? {
        let run = row.get(0)?;
        if !*eligible.entry(run).or_insert_with(|| {
            row.get::<_, String>(5)
                .ok()
                .and_then(|cmd| runner::parse_user_command(&cmd).ok())
                .is_some_and(|args| {
                    matches!(
                        runner::subcommand(&args),
                        Some("build" | "run" | "test" | "seed" | "snapshot")
                    ) && !args.iter().any(|arg| {
                        matches!(
                            arg.split('=').next(),
                            Some("--empty" | "--profile" | "--profiles-dir" | "--project-dir")
                        )
                    })
                })
        }) {
            continue;
        }
        let id: String = row.get(2)?;
        let status: String = row.get(3)?;
        if let Some(inv) = row.get::<_, Option<String>>(1)? {
            h.invocations.insert(run, inv);
        }
        if matches!(status.as_str(), "success" | "pass") {
            if let Some(t) = row
                .get::<_, Option<f64>>(4)?
                .filter(|t| t.is_finite() && *t > 0.)
            {
                h.times.entry(id.clone()).or_default().push(t);
            }
        }
        h.latest.entry(id).or_insert((run, status));
    }
    Ok(h)
}

fn estimate(
    m: &SlimManifest,
    ids: HashSet<&str>,
    times: &HashMap<String, Vec<f64>>,
) -> BuildEstimate {
    let mut e = BuildEstimate {
        total: ids.len(),
        ..Default::default()
    };
    let mut durations = HashMap::new();
    let mut degree: HashMap<_, usize> = ids.iter().map(|&id| (id, 0)).collect();
    for &id in &ids {
        for child in m.child_map.get(id).into_iter().flatten() {
            if let Some(d) = degree.get_mut(child.as_str()) {
                *d += 1;
            }
        }
        if let Some(samples) = times.get(id) {
            let mut s = samples.clone();
            s.sort_by(f64::total_cmp);
            let median = (s[(s.len() - 1) / 2] + s[s.len() / 2]) / 2.;
            durations.insert(id, median);
            e.serial += median;
            e.timed += 1;
        }
    }
    let mut queue: VecDeque<_> = degree
        .iter()
        .filter_map(|(&k, &v)| (v == 0).then_some(k))
        .collect();
    let mut start = HashMap::<&str, f64>::new();
    while let Some(id) = queue.pop_front() {
        let end = start.get(id).copied().unwrap_or_default()
            + durations.get(id).copied().unwrap_or_default();
        e.parallel = e.parallel.max(end);
        for child in m.child_map.get(id).into_iter().flatten() {
            if let Some(d) = degree.get_mut(child.as_str()) {
                let t = start.entry(child).or_default();
                *t = t.max(end);
                *d -= 1;
                if *d == 0 {
                    queue.push_back(child);
                }
            }
        }
    }
    e
}

pub fn plan(
    m: &SlimManifest,
    roots: &[ChangeNode],
    impact: &[ImpactNode],
    selectors: &[String],
    h: History,
    current: &Evidence,
    runs: &Path,
) -> BuildPlan {
    let mut saved = HashMap::new();
    let mut checks = vec![];
    let mut changed = HashSet::new();
    let mut outstanding = HashSet::new();
    let mut remaining = vec![];
    let tasks = |id: &str| {
        let mut ids = Vec::new();
        if let Some((id, node)) = m.nodes.get_key_value(id) {
            if node.config.materialized.as_deref() != Some("ephemeral") {
                ids.push(id.as_str());
            }
        }
        ids.extend(m.tests_of(id));
        ids
    };
    for (node, selector) in roots
        .iter()
        .filter(|n| !matches!(n.change, ChangeKind::Disabled | ChangeKind::Deleted))
        .zip(selectors)
    {
        let id = &node.unique_id;
        let ids = tasks(id);
        changed.extend(ids.iter().copied());
        let last = h.latest.get(id);
        let mut differences = vec![];
        let state = if !ids.contains(&id.as_str()) {
            "indirect"
        } else if let Some((run, status)) = last {
            let previous = saved.entry(*run).or_insert_with(|| {
                saved_signatures(
                    &runs.join(run.to_string()).join("state"),
                    h.invocations.get(run)?,
                )
            });
            let changes = previous.as_ref().and_then(|p| {
                let mut both = ids.clone();
                both.extend(p.get(id)?.tests.iter().map(String::as_str));
                causes(p, current, &both)
            });
            if changes.is_none() {
                "unavailable"
            } else if let Some(changed) = changes.filter(|v| !v.is_empty()) {
                differences = changed;
                "stale"
            } else if ids.iter().any(|k| {
                h.latest.get(*k).is_some_and(|(r, s)| {
                    r >= run && matches!(s.as_str(), "fail" | "error" | "runtime error")
                })
            }) {
                "failed"
            } else if status != "success" {
                "incomplete"
            } else if ids.len() == 1 {
                "untested"
            } else if ids.iter().all(|k| {
                h.latest
                    .get(*k)
                    .is_some_and(|(r, s)| r == run && matches!(s.as_str(), "pass" | "success"))
            }) {
                "verified"
            } else {
                "incomplete"
            }
        } else {
            "unknown"
        };
        if !matches!(state, "verified" | "untested" | "indirect") {
            outstanding.extend(ids);
            remaining.push(selector.clone());
        }
        checks.push(BuildCheck {
            causes: differences,
            unique_id: id.clone(),
            state: state.into(),
            run_id: last.map(|x| x.0),
        });
    }
    let mut all = changed.clone();
    for n in impact {
        all.extend(tasks(&n.unique_id));
    }
    BuildPlan {
        target: h.target,
        checks,
        changed: estimate(m, changed, &h.times),
        impacted: estimate(m, all, &h.times),
        outstanding: estimate(m, outstanding, &h.times),
        command: (!remaining.is_empty()).then(|| compute::build_command(&remaining, false, None)),
        selectors: remaining,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn only_a_matching_local_build_and_passing_tests_verify() {
        let store = crate::store::Store::open_in_memory().unwrap();
        store
            .call(|c| {
                assert_verification(c);
                Ok(())
            })
            .await
            .unwrap();
    }

    fn assert_verification(c: &rusqlite::Connection) {
        c.execute_batch("INSERT INTO projects(id,name,path,added_at) VALUES(1,'p','p','now');
            INSERT INTO runs(id,project_id,command,target,status,finished_at,invocation_id)
            VALUES (1,1,'build','dev','success','now','abc'), (2,1,'build --empty','dev','success','now','empty'),
                (3,1,'build','prod','success','now','other'), (4,1,'compile','dev','success','now','compile');
            INSERT INTO node_results(run_id,project_id,unique_id,name,resource_type,status,execution_time)
            SELECT id,1,'model.p.a','a','model','success',id FROM runs;
            INSERT INTO node_results(run_id,project_id,unique_id,name,resource_type,status,execution_time)
            VALUES(1,1,'test.p.t','t','test','pass',2);").unwrap();
        let m = json!({"metadata":{"invocation_id":"abc"},"nodes":{
            "model.p.a":{"unique_id":"model.p.a","resource_type":"model","name":"a","raw_code":"select 1"},
            "test.p.t":{"raw_code":"check","depends_on":{"nodes":["model.p.a"]}}
        },"child_map":{"model.p.a":["test.p.t"]}});
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("1/state");
        std::fs::create_dir_all(&saved).unwrap();
        let bytes = serde_json::to_vec(&m).unwrap();
        std::fs::write(saved.join("manifest.json"), &bytes).unwrap();
        // Simulate a pre-upgrade snapshot that has no current fingerprint file.
        assert!(saved_signatures(&saved, "other").is_none());
        let slim = SlimManifest::from_slice(&bytes).unwrap();
        let rows = [serde_json::from_value(m["nodes"]["model.p.a"].clone()).unwrap()];
        let roots = compute::classify(&rows, &SlimManifest::default(), &slim, None, |_| None);
        let make = |m: &Value| {
            let h = history(c, 1, Some("dev".into())).unwrap();
            plan(
                &slim,
                &roots.roots,
                &[],
                &roots.selectors,
                h,
                &evidence(m),
                dir.path(),
            )
        };
        let ok = make(&m);
        assert_eq!(ok.checks[0].state, "verified");
        assert_eq!(ok.changed.serial, 3.);
        assert!(ok.command.is_none());
        c.execute(
            "UPDATE node_results SET status='fail' WHERE unique_id='test.p.t'",
            [],
        )
        .unwrap();
        let fail = make(&m);
        assert_eq!(fail.checks[0].state, "failed");
        assert_eq!(fail.command.as_deref(), Some("build -s a"));
        assert!(saved.join("definitions-v3.json").exists());
        std::fs::remove_dir_all(&saved).unwrap();
        assert_eq!(make(&m).checks[0].state, "unavailable");
        std::fs::create_dir_all(&saved).unwrap();
        std::fs::write(saved.join("manifest.json"), &bytes).unwrap();
        let mut edited = m;
        edited["nodes"]["test.p.t"]["raw_code"] = json!("new check");
        assert_eq!(make(&edited).checks[0].state, "stale");
    }

    #[test]
    fn verification_tracks_upstream_sql_and_test_edits() {
        let mut m = json!({"nodes":{
            "model.p.a":{"raw_code":"select 1"},
            "model.p.b":{"raw_code":"select *","depends_on":{"nodes":["model.p.a"]}},
            "test.p.t":{"raw_code":"check","depends_on":{"nodes":["model.p.b"]}}
        }});
        let before = signatures(&m);
        m["nodes"]["test.p.t"]["depends_on"]["macros"] = json!(["macro.dbt.get_where_subquery"]);
        assert_eq!(before, signatures(&m));
        m["nodes"]["model.p.a"]["raw_code"] = json!("select 2");
        let after = signatures(&m);
        assert_ne!(before["model.p.b"], after["model.p.b"]);
        m["nodes"]["test.p.t"]["raw_code"] = json!("other");
        assert_ne!(after["test.p.t"], signatures(&m)["test.p.t"]);
    }

    #[test]
    fn flattened_macro_edges_are_redundant_but_helper_edits_propagate() {
        let mut m = json!({"nodes":{
            "model.p.a":{"depends_on":{"macros":["macro.p.outer"]}},
            "model.p.b":{"depends_on":{"nodes":["model.p.a"]}}
        },"macros":{
            "macro.p.outer":{"depends_on":{"macros":["macro.p.mid"]}},
            "macro.p.mid":{"depends_on":{"macros":["macro.p.inner"]}},
            "macro.p.inner":{"macro_sql":"original"}
        }});
        let built = signatures(&m);
        m["nodes"]["model.p.a"]["depends_on"]["macros"] = json!([
            "macro.p.inner",
            "macro.p.outer",
            "macro.p.mid",
            "macro.p.mid"
        ]);
        assert_eq!(built, signatures(&m));
        m["macros"]["macro.p.inner"]["macro_sql"] = json!("edited");
        assert_ne!(built["model.p.b"], signatures(&m)["model.p.b"]);
    }

    #[test]
    fn run_only_macro_calls_compare_the_helper_body() {
        let mut m = json!({"nodes":{
            "model.p.a":{"depends_on":{"macros":["macro.p.hook"]}},
            "model.p.b":{"depends_on":{"nodes":["model.p.a"]}}
        },"macros":{"macro.p.hook":{"macro_sql":"original"}}});
        let built = evidence(&m);
        m["nodes"]["model.p.a"]["depends_on"]["macros"] = json!([]);
        let ids = ["model.p.b"];
        assert!(causes(&built, &evidence(&m), &ids).unwrap().is_empty());
        m["macros"]["macro.p.hook"]["macro_sql"] = json!("edited");
        assert_eq!(
            causes(&built, &evidence(&m), &ids).unwrap(),
            ["macro.p.hook"]
        );
    }

    #[test]
    fn parallel_nodes_overlap_and_missing_times_are_visible() {
        let m = SlimManifest::from_slice(br#"{"child_map":{"a":["b","c"]}}"#).unwrap();
        let times = HashMap::from([
            ("a".into(), vec![1., 2., 50.]),
            ("b".into(), vec![3.]),
            ("c".into(), vec![4.]),
        ]);
        let e = estimate(&m, HashSet::from(["a", "b", "c", "d"]), &times);
        assert_eq!((e.parallel, e.serial, e.timed, e.total), (6., 9., 3, 4));
    }
}
