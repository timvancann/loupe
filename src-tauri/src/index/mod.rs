//! In-memory project index (spec §4.3): nodes, graph, tests and columns per node, search.
//! Built off the async runtime and swapped in whole, so readers never see a half-built index.

pub mod graph;
pub mod macros;
pub mod search;
pub mod test_sql;

use crate::artifacts::{manifest, Artifacts};
use crate::types::{ColumnEdge, ConfigEntry, ExposureInfo, YamlRule};
use std::collections::{BTreeMap, HashMap};

pub type Ix = u32;

#[derive(Debug)]
pub struct Column {
    pub name: String,
    pub data_type: Option<String>,
    pub description: String,
    pub tests: Vec<String>,
    pub meta: manifest::Meta,
    /// Column and model-level constraints on it, as display words.
    pub constraints: Vec<String>,
}

/// Model governance shown as header chips (ruling 11).
#[derive(Debug, Default)]
pub struct Governance {
    pub access: Option<String>,
    pub contract_enforced: Option<bool>,
    pub version: Option<String>,
    pub latest_version: Option<String>,
    pub group: Option<String>,
    /// meta.owner, else the group's owner.
    pub owner: Option<String>,
}

/// A source's freshness config.
#[derive(Debug, Default)]
pub struct SourceFreshness {
    pub loaded_at_field: Option<String>,
    pub warn_after: Option<f64>,
    pub error_after: Option<f64>,
}

#[derive(Debug)]
pub struct Node {
    constraints: Vec<YamlRule>,
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub package_name: String,
    /// original_file_path
    pub path: Option<String>,
    /// Folder inside its resource path, e.g. "marts/finance".
    pub folder: String,
    pub description: String,
    pub tags: Vec<String>,
    pub materialized: Option<String>,
    pub relation: Option<String>,
    pub raw_code: Option<String>,
    pub source_name: Option<String>,
    pub layer: &'static str,
    pub columns: Vec<Column>,
    /// Tests: short generic test name (e.g. "not_null") and the column it checks.
    pub test_name: Option<String>,
    pub test_column: Option<String>,
    /// Tests: the node whose column `test_column` names, the manifest's attached node or else
    /// the only parent. None when that is ambiguous (an older manifest, a test on two models).
    pub test_attached: Option<Ix>,
    /// Data tests: what finds their compiled SQL and builds their failing-rows query.
    pub test_source: Option<test_sql::TestSource>,
    /// All depends_on edges that resolve inside the index.
    pub parents: Vec<Ix>,
    pub children: Vec<Ix>,
    /// Tests (data and unit) attached to this node.
    pub tests: Vec<Ix>,
    /// The config keys the user set, in display order (snapshot keys first).
    pub config: Vec<ConfigEntry>,
    pub governance: Governance,
    /// Sources only.
    pub freshness: Option<SourceFreshness>,
    pub exposure: Option<ExposureInfo>,
    /// Merged source_meta, meta and config.meta; empty when none.
    pub meta: manifest::Meta,
    /// Macros it calls (depends_on.macros).
    pub macros: Vec<String>,
}

impl Node {
    pub fn is_test(&self) -> bool {
        self.resource_type == "test" || self.resource_type == "unit_test"
    }
}

pub struct Index {
    pub project_name: String,
    pub generated_at: Option<String>,
    pub adapter: Option<String>,
    pub nodes: Vec<Node>,
    by_id: HashMap<String, Ix>,
    by_path: HashMap<String, Ix>,
    pub column_lineage: Vec<ColumnEdge>,
    pub column_lineage_file: bool,
    search: search::SearchIndex,
    /// Manifest entries loupe only counts: semantic models, metrics, saved queries, the
    /// project's own macros.
    extra_counts: BTreeMap<String, u32>,
    /// Macro names for `run-operation`: the project's own first, then installed packages'
    /// (dbt's built-in ones left out).
    pub macro_names: Vec<String>,
    /// Every macro (project, packages, dbt), sorted by unique id.
    pub macros: Vec<macros::MacroInfo>,
    macro_by_id: HashMap<String, usize>,
}

/// Resource types shown in the sidebar tree and searched.
pub const BROWSABLE: &[&str] = &[
    "model", "source", "seed", "snapshot", "exposure", "analysis",
];

impl Index {
    pub fn build(a: Artifacts, root_project: &str) -> Index {
        let manifest::Manifest {
            metadata,
            nodes,
            sources,
            exposures,
            unit_tests,
            semantic_models,
            metrics,
            saved_queries,
            macros,
            groups,
        } = a.manifest;
        // group name -> its owner, for the owner chip
        let group_owner: HashMap<String, String> = groups
            .into_values()
            .filter_map(|g| {
                let o = g.owner?;
                let who = nonempty(o.name).or_else(|| nonempty(o.email))?;
                Some((g.name, who))
            })
            .collect();
        let project_name = metadata
            .project_name
            .clone()
            .unwrap_or_else(|| root_project.to_string());
        let (macros, macro_by_id) =
            macros::build(macros, &project_name, metadata.adapter_type.as_deref());
        use crate::types::MacroOrigin;
        // Macros of the project itself, not of dbt and installed packages.
        let own_macros = macros
            .iter()
            .filter(|m| m.origin == MacroOrigin::Project)
            .count();
        let mut macro_names: Vec<(bool, String)> = macros
            .iter()
            .filter(|m| m.origin != MacroOrigin::Dbt)
            .map(|m| (m.origin != MacroOrigin::Project, m.name.clone()))
            .collect();
        macro_names.sort();
        let mut seen = std::collections::HashSet::new();
        macro_names.retain(|(_, n)| seen.insert(n.clone()));
        let macro_names: Vec<String> = macro_names.into_iter().map(|(_, n)| n).collect();
        let extra_counts: BTreeMap<String, u32> = [
            ("semantic_model", semantic_models.0.len()),
            ("metric", metrics.0.len()),
            ("saved_query", saved_queries.0.len()),
            ("macro", own_macros),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| (k.to_string(), n as u32))
        .collect();
        let mut raw: Vec<(manifest::Node, manifest::Config)> = nodes
            .into_values()
            .chain(sources.into_values())
            .chain(exposures.into_values())
            .chain(unit_tests.into_values())
            // dbt show --inline leaves a "model..inline" node with no package behind
            .filter(|n| !n.package_name.is_empty() && !n.unique_id.is_empty())
            .map(|n| {
                let c = n.typed_config();
                (n, c)
            })
            .filter(|(_, c)| c.enabled != Some(false))
            .collect();
        raw.sort_by(|a, b| a.0.unique_id.cmp(&b.0.unique_id));

        let by_id: HashMap<String, Ix> = raw
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.unique_id.clone(), i as Ix))
            .collect();

        let mut out: Vec<Node> = Vec::with_capacity(raw.len());
        let mut deps: Vec<Vec<String>> = Vec::with_capacity(raw.len());
        let mut test_targets: Vec<Option<String>> = Vec::with_capacity(raw.len());
        for (mut n, mut cfg) in raw {
            let folder = folder_of(
                n.path.as_deref(),
                n.original_file_path.as_deref(),
                &n.resource_type,
            );
            let layer = layer_of(&folder, &n.name);
            let materialized = cfg.materialized.clone().filter(|m| !m.is_empty());
            let relation = relation_of(&n, &cfg);
            let config = set_config(&n);
            let exposure = (n.resource_type == "exposure").then(|| exposure_of(&n));
            // The source's meta, then the node's own, then config.meta (dbt v2's place for it).
            let meta = manifest::merge_meta([n.source_meta.take(), n.meta.take(), cfg.meta.take()]);
            let governance = governance_of(&mut n, &mut cfg, &meta, &group_owner);
            let freshness = (n.resource_type == "source").then(|| freshness_of(&mut n, &mut cfg));
            let model_constraints = std::mem::take(&mut n.constraints);
            let is_test = n.resource_type == "test" || n.resource_type == "unit_test";
            test_targets.push(if is_test {
                n.attached_node
                    .clone()
                    .or_else(|| n.tested_node_unique_id.clone())
            } else {
                None
            });
            let (dep_nodes, dep_macros) = n
                .depends_on
                .map(|d| (d.nodes, d.macros))
                .unwrap_or_default();
            deps.push(dep_nodes);
            let (test_name, test_kwargs) = n
                .test_metadata
                .map(|t| (t.name, t.kwargs))
                .unwrap_or_default();
            let test_source = (n.resource_type == "test").then(|| test_sql::TestSource {
                file: n.path.clone(),
                original: n.original_file_path.clone(),
                compiled_path: n.compiled_path.clone(),
                kwargs: test_kwargs,
            });
            let constraints = model_constraints
                .iter()
                .map(|c| constraint_rule(c, c.columns.clone()))
                .chain(n.columns.0.iter().flat_map(|(name, col)| {
                    col.constraints
                        .iter()
                        .map(move |c| constraint_rule(c, vec![name.clone()]))
                }))
                .collect();
            out.push(Node {
                constraints,
                unique_id: n.unique_id,
                name: n.name,
                resource_type: n.resource_type,
                package_name: n.package_name,
                path: n.original_file_path,
                folder,
                description: n.description,
                tags: n.tags,
                materialized,
                relation,
                raw_code: n.raw_code,
                source_name: n.source_name,
                layer,
                columns: n
                    .columns
                    .0
                    .into_iter()
                    .map(|(k, c)| {
                        let name = if c.name.is_empty() { k } else { c.name };
                        let constraints = c
                            .constraints
                            .iter()
                            .chain(model_constraints.iter().filter(|m| {
                                m.columns.iter().any(|x| x.eq_ignore_ascii_case(&name))
                            }))
                            .filter(|c| !c.kind.is_empty())
                            .map(constraint_label)
                            .fold(Vec::new(), |mut v, l| {
                                if !v.contains(&l) {
                                    v.push(l);
                                }
                                v
                            });
                        Column {
                            name,
                            data_type: c.data_type.filter(|t| !t.is_empty()),
                            description: c.description,
                            tests: vec![],
                            meta: manifest::merge_meta([c.meta, c.config.and_then(|c| c.meta)]),
                            constraints,
                        }
                    })
                    .collect(),
                test_name,
                test_column: n.column_name,
                test_attached: None,
                test_source,
                parents: vec![],
                children: vec![],
                tests: vec![],
                config,
                governance,
                freshness,
                exposure,
                meta,
                macros: dep_macros,
            });
        }

        // Graph edges and test attachment.
        for (i, d) in deps.iter().enumerate() {
            let mut parents: Vec<Ix> = d.iter().filter_map(|p| by_id.get(p).copied()).collect();
            parents.sort_unstable();
            parents.dedup();
            for &p in &parents {
                out[p as usize].children.push(i as Ix);
            }
            if out[i].is_test() {
                let targets: Vec<Ix> = match test_targets[i].as_ref().and_then(|t| by_id.get(t)) {
                    Some(&t) => vec![t],
                    None => parents.clone(),
                };
                for &t in &targets {
                    out[t as usize].tests.push(i as Ix);
                }
                if let [only] = targets[..] {
                    out[i].test_attached = Some(only);
                }
            }
            out[i].parents = parents;
        }

        // Column tests by short name.
        let mut col_tests: Vec<(Ix, String, String)> = Vec::new();
        for n in &out {
            if let (Some(col), Some(short), Some(t)) =
                (&n.test_column, &n.test_name, n.test_attached)
            {
                col_tests.push((t, col.clone(), short.clone()));
            }
        }
        for (t, col, short) in col_tests {
            let node = &mut out[t as usize];
            if let Some(c) = node
                .columns
                .iter_mut()
                .find(|c| c.name.eq_ignore_ascii_case(&col))
            {
                if !c.tests.contains(&short) {
                    c.tests.push(short);
                }
            }
        }

        merge_types(&mut out, &by_id, a.catalog.as_ref(), &a.node_columns);

        let by_path = out
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_test() && n.resource_type != "source")
            .filter_map(|(i, n)| n.path.clone().map(|p| (p, i as Ix)))
            .collect();
        let search = search::SearchIndex::new(&out, &macros);

        Index {
            project_name,
            generated_at: metadata.generated_at,
            adapter: metadata.adapter_type,
            nodes: out,
            by_id,
            by_path,
            column_lineage: a.column_lineage,
            column_lineage_file: a.column_lineage_file,
            search,
            extra_counts,
            macro_names,
            macros,
            macro_by_id,
        }
    }

    pub fn macro_info(&self, unique_id: &str) -> Option<&macros::MacroInfo> {
        self.macro_by_id.get(unique_id).map(|&i| &self.macros[i])
    }

    pub fn yaml_rules(&self, n: &Node) -> Vec<YamlRule> {
        let mut rules = n.constraints.clone();
        for &idx in &n.tests {
            let t = self.node(idx);
            if t.test_name.as_deref() != Some("relationships")
                || t.test_attached.map(|i| self.node(i).unique_id.as_str())
                    != Some(n.unique_id.as_str())
            {
                continue;
            }
            let Some(args) = t.test_source.as_ref().and_then(|s| s.kwargs.as_ref()) else {
                continue;
            };
            rules.push(YamlRule {
                kind: "relationships".into(),
                columns: t.test_column.clone().into_iter().collect(),
                detail: None,
                target: args["to"].as_str().map(str::to_owned),
                target_id: None,
                fields: args["field"]
                    .as_str()
                    .map(str::to_owned)
                    .into_iter()
                    .collect(),
                test_id: Some(t.unique_id.clone()),
            });
        }
        for r in &mut rules {
            let Some((kind, args)) = r.target.as_deref().and_then(test_sql::parse_ref) else {
                continue;
            };
            let mut candidates = self.nodes.iter().filter(|m| {
                if args.last() != Some(&m.name) {
                    return false;
                }
                if kind == "source" {
                    m.resource_type == "source" && m.source_name.as_ref() == args.first()
                } else {
                    matches!(m.resource_type.as_str(), "model" | "seed" | "snapshot")
                        && (args.len() == 1 || args.first() == Some(&m.package_name))
                }
            });
            if let Some(target) = candidates.next().filter(|_| candidates.next().is_none()) {
                r.target_id = Some(target.unique_id.clone());
                r.target = Some(args.join("."));
            }
        }
        rules
    }

    pub fn ix(&self, unique_id: &str) -> Option<Ix> {
        self.by_id.get(unique_id).copied()
    }

    pub fn get(&self, unique_id: &str) -> Option<&Node> {
        self.ix(unique_id).map(|i| &self.nodes[i as usize])
    }

    pub fn node(&self, ix: Ix) -> &Node {
        &self.nodes[ix as usize]
    }

    /// The node defined in this file (relative to the project folder), not counting tests.
    pub fn by_file(&self, rel_path: &str) -> Option<&Node> {
        self.by_path.get(rel_path).map(|&i| &self.nodes[i as usize])
    }

    pub fn counts(&self) -> BTreeMap<String, u32> {
        let mut m = self.extra_counts.clone();
        for n in &self.nodes {
            *m.entry(n.resource_type.clone()).or_insert(0) += 1;
        }
        m
    }

    /// The node a test is attached to (the first one, for tests on two), where its result shows.
    pub fn test_of(&self, unique_id: &str) -> Option<&Node> {
        let t = self.ix(unique_id)?;
        self.nodes.iter().find(|n| n.tests.contains(&t))
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<crate::types::SearchHit> {
        self.search.search(&self.nodes, query, limit)
    }
}

fn merge_types(
    nodes: &mut [Node],
    by_id: &HashMap<String, Ix>,
    catalog: Option<&crate::artifacts::catalog::Catalog>,
    node_columns: &[crate::artifacts::parquet::NodeColumn],
) {
    // Manifest data_type wins, then catalog.json, then node_columns.parquet (ruling 15).
    if let Some(cat) = catalog {
        for n in nodes.iter_mut() {
            let Some(entry) = cat.entry(&n.unique_id) else {
                continue;
            };
            let mut extra: Vec<(&i64, &crate::artifacts::catalog::Column)> = Vec::new();
            for cc in entry.columns.values() {
                let name = if cc.name.is_empty() {
                    continue;
                } else {
                    &cc.name
                };
                match n
                    .columns
                    .iter_mut()
                    .find(|c| c.name.eq_ignore_ascii_case(name))
                {
                    Some(c) => {
                        if c.data_type.is_none() {
                            c.data_type = cc.data_type.clone();
                        }
                    }
                    None => extra.push((cc.index.as_ref().unwrap_or(&i64::MAX), cc)),
                }
            }
            extra.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.name.cmp(&b.1.name)));
            for (_, cc) in extra {
                n.columns.push(Column {
                    name: cc.name.clone(),
                    data_type: cc.data_type.clone(),
                    description: String::new(),
                    tests: vec![],
                    meta: Default::default(),
                    constraints: vec![],
                });
            }
        }
    }
    let mut by_node: HashMap<Ix, Vec<&crate::artifacts::parquet::NodeColumn>> = HashMap::new();
    for nc in node_columns {
        if let Some(&i) = by_id.get(&nc.node) {
            by_node.entry(i).or_default().push(nc);
        }
    }
    for (i, mut cols) in by_node {
        cols.sort_by_key(|c| c.index.unwrap_or(i64::MAX));
        let n = &mut nodes[i as usize];
        for nc in cols {
            match n
                .columns
                .iter_mut()
                .find(|c| c.name.eq_ignore_ascii_case(&nc.column))
            {
                Some(c) => {
                    if c.data_type.is_none() {
                        c.data_type = nc.data_type.clone();
                    }
                }
                None => n.columns.push(Column {
                    name: nc.column.clone(),
                    data_type: nc.data_type.clone(),
                    description: String::new(),
                    tests: vec![],
                    meta: Default::default(),
                    constraints: vec![],
                }),
            }
        }
    }
}

/// Folder inside the resource path: "models/marts/finance/x.sql" gives "marts/finance".
fn folder_of(path: Option<&str>, original: Option<&str>, resource_type: &str) -> String {
    // For models, seeds and snapshots manifest `path` is already relative to the resource path.
    let rel = match resource_type {
        "model" | "seed" | "snapshot" | "analysis" => path.or(original),
        _ => original.map(|o| o.split_once('/').map(|(_, rest)| rest).unwrap_or("")),
    };
    let Some(rel) = rel else { return String::new() };
    match rel.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

/// staging / intermediate / marts from folder names, then name prefixes.
pub fn layer_of(folder: &str, name: &str) -> &'static str {
    for seg in folder.split('/').map(str::to_ascii_lowercase) {
        match seg.as_str() {
            "staging" | "stg" => return "staging",
            "intermediate" | "int" => return "intermediate",
            "marts" | "mart" => return "marts",
            _ => {}
        }
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("stg_") {
        "staging"
    } else if lower.starts_with("int_") {
        "intermediate"
    } else if lower.starts_with("fct_") || lower.starts_with("dim_") {
        "marts"
    } else {
        "other"
    }
}

/// Snapshot config keys, shown first and in this order.
const SNAPSHOT_KEYS: &[&str] = &[
    "strategy",
    "unique_key",
    "updated_at",
    "check_cols",
    "hard_deletes",
    "invalidate_hard_deletes",
    "dbt_valid_to_current",
    "snapshot_meta_column_names",
    "target_database",
    "target_schema",
];

/// Shown elsewhere on the page (chip, tags) or always filled in by dbt.
const NOT_SHOWN: &[&str] = &["enabled", "materialized", "tags", "meta"];
/// Defaults dbt writes into the rendered config; skipped when we cannot tell what the user set.
const DEFAULT_NOISE: &[&str] = &[
    "quoting",
    "static_analysis",
    "persist_docs",
    "docs",
    "on_configuration_change",
    "packages",
    "lookback",
    "column_types",
];

/// A value worth showing: not null, empty, or an object of only nulls.
fn is_set(v: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match v {
        Null => false,
        String(s) => !s.is_empty(),
        Array(a) => !a.is_empty(),
        Object(o) => o.values().any(is_set),
        _ => true,
    }
}

/// Sources: shown in the source block instead.
const SOURCE_NOT_SHOWN: &[&str] = &["freshness", "loaded_at_field"];

/// The config keys a resource sets (ruling 11), then the rest by name. A key counts as set
/// when `unrendered_config` names it (the rendered config also carries dbt's defaults). With
/// no `unrendered_config` at all, everything but dbt's usual defaults shows. Snapshots show
/// their snapshot keys first, and always when they have a value.
fn set_config(n: &manifest::Node) -> Vec<ConfigEntry> {
    // The raw value is valid JSON already; anything but an object (or null) is a manifest we do
    // not understand, so say so instead of quietly showing no config.
    let map = match n.config.as_ref().map(|c| serde_json::from_str(c.get())) {
        None | Some(Ok(serde_json::Value::Null)) => return vec![],
        Some(Ok(serde_json::Value::Object(map))) => map,
        Some(Ok(other)) => {
            eprintln!(
                "loupe: config of {} is not an object, showing none: {other}",
                n.unique_id
            );
            return vec![];
        }
        Some(Err(e)) => {
            eprintln!("loupe: config of {} is unreadable: {e}", n.unique_id);
            return vec![];
        }
    };
    let snapshot = n.resource_type == "snapshot";
    let user: Option<&[String]> = n
        .unrendered_config
        .as_ref()
        .map(|k| k.0.as_slice())
        // an empty one says nothing was set, except for snapshots, whose keys may come from
        // older YAML that dbt does not list
        .filter(|k| !snapshot || !k.is_empty());
    let wanted = |k: &str| match user {
        Some(keys) => (snapshot && SNAPSHOT_KEYS.contains(&k)) || keys.iter().any(|u| u == k),
        None => !DEFAULT_NOISE.contains(&k),
    };
    let mut out: Vec<ConfigEntry> = Vec::new();
    if snapshot {
        for k in SNAPSHOT_KEYS {
            if let Some(v) = map.get(*k).filter(|v| is_set(v)) {
                out.push(ConfigEntry {
                    key: k.to_string(),
                    value: v.clone(),
                });
            }
        }
    }
    for (k, v) in &map {
        if (snapshot && SNAPSHOT_KEYS.contains(&k.as_str()))
            || NOT_SHOWN.contains(&k.as_str())
            || (n.resource_type == "source" && SOURCE_NOT_SHOWN.contains(&k.as_str()))
        {
            continue;
        }
        if is_set(v) && wanted(k) {
            out.push(ConfigEntry {
                key: k.clone(),
                value: v.clone(),
            });
        }
    }
    out
}

fn nonempty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty())
}

/// Access, contract, version, group and owner. Config wins over the top-level fields.
fn governance_of(
    n: &mut manifest::Node,
    cfg: &mut manifest::Config,
    meta: &manifest::Meta,
    group_owner: &HashMap<String, String>,
) -> Governance {
    let model = n.resource_type == "model";
    let group = nonempty(cfg.group.take()).or_else(|| nonempty(n.group.take()));
    let meta_owner = match meta.get("owner") {
        Some(serde_json::Value::String(s)) => nonempty(Some(s.clone())),
        Some(serde_json::Value::Object(o)) => ["name", "email"]
            .iter()
            .find_map(|k| o.get(*k).and_then(|v| v.as_str()))
            .and_then(|s| nonempty(Some(s.to_string()))),
        _ => None,
    };
    let owner = meta_owner.or_else(|| group.as_ref().and_then(|g| group_owner.get(g).cloned()));
    Governance {
        access: model
            .then(|| nonempty(cfg.access.take()).or_else(|| nonempty(n.access.take())))
            .flatten(),
        contract_enforced: model
            .then(|| {
                cfg.contract
                    .as_ref()
                    .or(n.contract.as_ref())
                    .map(|c| c.enforced.unwrap_or(false))
            })
            .flatten(),
        version: n.version.take(),
        latest_version: n.latest_version.take(),
        group,
        owner,
    }
}

/// A source's loaded_at_field and limits in seconds; config wins over the top-level fields.
fn freshness_of(n: &mut manifest::Node, cfg: &mut manifest::Config) -> SourceFreshness {
    let secs = |l: Option<&manifest::FreshnessLimit>| -> Option<f64> {
        let l = l?;
        let unit = match l.period.as_deref()? {
            "minute" => 60.0,
            "hour" => 3600.0,
            "day" => 86400.0,
            _ => return None,
        };
        Some(l.count? * unit)
    };
    let pick = |f: fn(&manifest::Freshness) -> Option<&manifest::FreshnessLimit>| {
        secs(cfg.freshness.as_ref().and_then(f)).or_else(|| secs(n.freshness.as_ref().and_then(f)))
    };
    let warn_after = pick(|f| f.warn_after.as_ref());
    let error_after = pick(|f| f.error_after.as_ref());
    SourceFreshness {
        loaded_at_field: nonempty(cfg.loaded_at_field.take())
            .or_else(|| nonempty(n.loaded_at_field.take())),
        warn_after,
        error_after,
    }
}

fn constraint_rule(c: &manifest::Constraint, columns: Vec<String>) -> YamlRule {
    YamlRule {
        kind: c.kind.clone(),
        columns,
        detail: c.expression.clone().or_else(|| c.name.clone()),
        target: c.to.clone(),
        target_id: None,
        fields: c.to_columns.clone(),
        test_id: None,
    }
}

/// "not_null", "primary_key", "check: amount >= 0".
fn constraint_label(c: &manifest::Constraint) -> String {
    match c
        .expression
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        Some(e) => format!("{}: {e}", c.kind),
        None => c.kind.clone(),
    }
}

fn exposure_of(n: &manifest::Node) -> ExposureInfo {
    let nonempty = |s: &Option<String>| s.clone().filter(|s| !s.trim().is_empty());
    ExposureInfo {
        label: nonempty(&n.label),
        exposure_type: nonempty(&n.exposure_type),
        maturity: nonempty(&n.maturity),
        owner_name: n.owner.as_ref().and_then(|o| nonempty(&o.name)),
        owner_email: n.owner.as_ref().and_then(|o| nonempty(&o.email)),
        url: nonempty(&n.url),
    }
}

fn relation_of(n: &manifest::Node, cfg: &manifest::Config) -> Option<String> {
    let ident = match n.resource_type.as_str() {
        "model" | "seed" | "snapshot" => n.alias.clone().unwrap_or_else(|| n.name.clone()),
        "source" => n.identifier.clone().unwrap_or_else(|| n.name.clone()),
        _ => return None,
    };
    if n.resource_type == "model" && cfg.materialized.as_deref() == Some("ephemeral") {
        return None;
    }
    let parts: Vec<&str> = [
        n.database.as_deref(),
        n.schema.as_deref(),
        Some(ident.as_str()),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect();
    Some(parts.join("."))
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use crate::artifacts::{catalog::Catalog, manifest::Manifest};

    pub fn fixture_index() -> Index {
        let manifest =
            Manifest::from_slice(include_bytes!("../../tests/fixtures/manifest_fixture.json"))
                .unwrap();
        let catalog =
            Catalog::from_slice(include_bytes!("../../tests/fixtures/catalog_fixture.json"))
                .unwrap();
        Index::build(
            Artifacts {
                manifest,
                catalog: Some(catalog),
                node_columns: vec![],
                column_lineage: vec![],
                column_lineage_file: false,
            },
            "loupe_fixture",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::fixture_index;
    use super::*;

    #[test]
    fn fixture_nodes_edges_tests_columns() {
        let ix = fixture_index();
        let counts = ix.counts();
        assert_eq!(counts["model"], 3);
        assert_eq!(counts["seed"], 1);
        assert_eq!(counts["source"], 1);
        assert_eq!(counts["unit_test"], 1);
        assert!(ix.get("model..inline").is_none());

        let orders = ix.get("model.loupe_fixture.orders").unwrap();
        let parents: Vec<_> = orders
            .parents
            .iter()
            .map(|&p| ix.node(p).name.as_str())
            .collect();
        assert_eq!(parents, vec!["stg_orders", "stg_payments"]);
        assert_eq!(orders.materialized.as_deref(), Some("table"));
        assert_eq!(orders.relation.as_deref(), Some("fixture.main.orders"));
        assert_eq!(orders.folder, "marts");
        assert_eq!(orders.layer, "marts");

        // data tests (not_null, relationships) and the unit test attach to orders
        let tests: Vec<_> = orders
            .tests
            .iter()
            .map(|&t| ix.node(t).resource_type.as_str())
            .collect();
        assert_eq!(tests.iter().filter(|t| **t == "test").count(), 2);
        assert_eq!(tests.iter().filter(|t| **t == "unit_test").count(), 1);
        // relationships test depends on stg_orders too but attaches only to orders
        let stg = ix.get("model.loupe_fixture.stg_orders").unwrap();
        assert_eq!(stg.tests.len(), 2);
        // data tests keep what finds and queries their SQL; unit tests have none
        let rel = ix
            .get("test.loupe_fixture.relationships_orders_order_id__order_id__ref_stg_orders_.33e869d613")
            .unwrap();
        let rules = ix.yaml_rules(orders);
        let relationship = rules.iter().find(|r| r.kind == "relationships").unwrap();
        assert_eq!(relationship.fields, ["order_id"]);
        assert_eq!(
            relationship.target_id.as_deref(),
            Some("model.loupe_fixture.stg_orders")
        );
        let src = rel.test_source.as_ref().unwrap();
        assert_eq!(src.original.as_deref(), Some("models/marts/schema.yml"));
        assert_eq!(
            src.kwargs.as_ref().unwrap()["to"].as_str(),
            Some("ref('stg_orders')")
        );
        let unit = orders
            .tests
            .iter()
            .map(|&t| ix.node(t))
            .find(|t| t.resource_type == "unit_test")
            .unwrap();
        assert!(unit.test_source.is_none());

        // columns: manifest order and descriptions, tests by short name, types merged
        let cols: Vec<_> = orders.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(&cols[..2], &["order_id", "revenue"]);
        assert!(
            cols.contains(&"customer"),
            "catalog-only columns are appended: {cols:?}"
        );
        let oid = &orders.columns[0];
        assert_eq!(
            oid.data_type.as_deref(),
            Some("integer"),
            "manifest data_type wins"
        );
        assert_eq!(oid.tests, vec!["not_null", "relationships"]);
        assert!(
            orders.columns[1].data_type.is_some(),
            "catalog type fills in"
        );

        let src = ix.get("source.loupe_fixture.raw.raw_payments").unwrap();
        assert_eq!(src.folder, "staging");
        assert_eq!(src.relation.as_deref(), Some("fixture.main.raw_payments"));
        assert_eq!(
            ix.by_file("models/marts/orders.sql").unwrap().name,
            "orders"
        );
    }

    #[test]
    fn snapshot_config_and_exposure_fields() {
        let json = br#"{
          "nodes": {
            "snapshot.p.snap": {
              "unique_id": "snapshot.p.snap", "resource_type": "snapshot", "name": "snap",
              "package_name": "p", "path": "l2/snap.yml",
              "config": {"alias": "cost", "materialized": "snapshot", "strategy": "check",
                "unique_key": ["a", "b"], "check_cols": "all", "hard_deletes": "new_record",
                "target_schema": "l2", "enabled": true, "tags": [], "pre-hook": [], "grants": {},
                "quoting": {"database": false}, "static_analysis": "baseline",
                "snapshot_meta_column_names": {"dbt_valid_from": null, "dbt_valid_to": null},
                "meta": {"dagster": {"group": "g"}, "both": "config"}},
              "meta": {"top": 1, "both": "top"},
              "columns": {"id": {"name": "id", "meta": {"pii": true}, "config": {"meta": {"owner": "ann"}}}},
              "unrendered_config": {"alias": "cost", "strategy": "check", "meta": {"x": 1}}
            }
          },
          "exposures": {
            "exposure.p.dash": {
              "unique_id": "exposure.p.dash", "resource_type": "exposure", "name": "dash",
              "package_name": "p", "label": "Dash", "type": "dashboard", "maturity": null,
              "owner": {"name": "Ann", "email": null}, "url": "https://x",
              "meta": {"omgeving": "acc", "power_bi": {"id": 3}},
              "depends_on": {"nodes": ["snapshot.p.snap"]}
            }
          }
        }"#;
        let ix = Index::build(
            Artifacts {
                manifest: manifest::Manifest::from_slice(json).unwrap(),
                catalog: None,
                node_columns: vec![],
                column_lineage: vec![],
                column_lineage_file: false,
            },
            "p",
        );
        let s = ix.get("snapshot.p.snap").unwrap();
        let keys: Vec<_> = s.config.iter().map(|e| e.key.as_str()).collect();
        // snapshot keys first in a fixed order, then user-set keys; defaults and empties dropped
        assert_eq!(
            keys,
            [
                "strategy",
                "unique_key",
                "check_cols",
                "hard_deletes",
                "target_schema",
                "alias",
            ]
        );
        assert_eq!(s.config[1].value, serde_json::json!(["a", "b"]));
        assert_eq!(s.materialized.as_deref(), Some("snapshot"));
        // meta lives in its own section: config.meta, merged over top-level meta
        assert_eq!(s.meta["dagster"]["group"], "g");
        assert_eq!(s.meta["top"], 1);
        assert_eq!(s.meta["both"], "config");
        assert_eq!(s.columns[0].meta["pii"], true);
        assert_eq!(s.columns[0].meta["owner"], "ann");

        let e = ix.get("exposure.p.dash").unwrap();
        assert!(e.config.is_empty());
        let x = e.exposure.as_ref().unwrap();
        assert_eq!(x.label.as_deref(), Some("Dash"));
        assert_eq!(x.exposure_type.as_deref(), Some("dashboard"));
        assert_eq!(x.maturity, None);
        assert_eq!(x.owner_name.as_deref(), Some("Ann"));
        assert_eq!(x.owner_email, None);
        assert_eq!(e.meta["power_bi"]["id"], 3);
        assert_eq!(e.parents.len(), 1);
    }

    /// Shapes from dbt-fusion 2.0 `parse` on the fixture project with a group, a contract,
    /// versions, constraints and seed config added (ruling 11).
    #[test]
    fn model_and_seed_config_governance_and_constraints() {
        let json = br#"{
          "groups": {
            "group.p.finance": {"name": "finance", "owner": {"email": "finance@example.com", "name": "Finance team"}}
          },
          "nodes": {
            "model.p.orders.v2": {
              "unique_id": "model.p.orders.v2", "resource_type": "model", "name": "orders",
              "package_name": "p", "path": "marts/orders_v2.sql",
              "access": "protected", "version": 2, "latest_version": 2, "group": "finance",
              "contract": {"alias_types": true, "enforced": true},
              "constraints": [{"type": "primary_key", "expression": null, "columns": ["order_id"]},
                  {"type":"foreign_key","columns":["order_id","revenue"],"to":"ref('stg')","to_columns":["id","amount"]}],
              "config": {"enabled": true, "materialized": "table", "access": "public", "group": "finance",
                "contract": {"alias_types": true, "enforced": true}, "lookback": 1, "docs": {"show": true},
                "quoting": {"database": true}, "on_configuration_change": "apply", "tags": [], "meta": {},
                "cluster_by": ["order_date"], "post-hook": []},
              "unrendered_config": {"access": "public", "contract": {"enforced": true}, "group": "finance",
                "materialized": "table", "cluster_by": ["order_date"]},
              "columns": {
                "order_id": {"name": "order_id", "constraints": [{"type": "not_null", "expression": null}]},
                "revenue": {"name": "revenue", "constraints": [{"type": "check", "expression": "revenue >= 0"}]}
              }
            },
            "model.p.stg": {
              "unique_id": "model.p.stg", "resource_type": "model", "name": "stg", "package_name": "p",
              "access": "protected", "contract": {"enforced": false},
              "config": {"materialized": "view", "access": "protected", "contract": {"enforced": false},
                "static_analysis": "baseline"},
              "unrendered_config": {"materialized": "view"},
              "meta": {"owner": "ann"}
            },
            "seed.p.raw_orders": {
              "unique_id": "seed.p.raw_orders", "resource_type": "seed", "name": "raw_orders",
              "package_name": "p", "path": "raw_orders.csv",
              "config": {"column_types": {"order_id": "integer"}, "enabled": true, "grants": {},
                "delimiter": ",", "post-hook": [], "static_analysis": "baseline",
                "quoting": {"database": true}, "materialized": "seed"},
              "unrendered_config": {"column_types": {"order_id": "integer"}, "delimiter": ","}
            },
            "seed.p.plain": {
              "unique_id": "seed.p.plain", "resource_type": "seed", "name": "plain", "package_name": "p",
              "config": {"enabled": true, "delimiter": ",", "materialized": "seed", "static_analysis": "baseline"},
              "unrendered_config": {}
            }
          },
          "sources": {
            "source.p.raw.orders": {
              "unique_id": "source.p.raw.orders", "resource_type": "source", "name": "orders",
              "source_name": "raw", "package_name": "p", "loaded_at_field": null,
              "freshness": {"warn_after": {"count": null, "period": null}},
              "config": {"loaded_at_field": "_loaded_at", "event_time": "ts", "schema_origin": "remote",
                "freshness": {"warn_after": {"count": 12, "period": "hour"}, "error_after": {"count": 2, "period": "day"}}},
              "unrendered_config": {"loaded_at_field": "_loaded_at", "event_time": "ts",
                "freshness": {"warn_after": {"count": 12, "period": "hour"}}},
              "depends_on": {"nodes": []}
            }
          }
        }"#;
        let ix = Index::build(
            Artifacts {
                manifest: manifest::Manifest::from_slice(json).unwrap(),
                catalog: None,
                node_columns: vec![],
                column_lineage: vec![],
                column_lineage_file: false,
            },
            "p",
        );
        let keys = |id: &str| -> Vec<String> {
            ix.get(id)
                .unwrap()
                .config
                .iter()
                .map(|e| e.key.clone())
                .collect()
        };

        // only what the user set; contract and access are no longer noise; materialized has its chip
        assert_eq!(
            keys("model.p.orders.v2"),
            ["access", "cluster_by", "contract", "group"]
        );
        let o = ix.get("model.p.orders.v2").unwrap();
        assert_eq!(
            o.config[2].value,
            serde_json::json!({"alias_types": true, "enforced": true})
        );
        let g = &o.governance;
        assert_eq!(
            g.access.as_deref(),
            Some("public"),
            "config wins over the top level"
        );
        assert_eq!(g.contract_enforced, Some(true));
        assert_eq!(g.version.as_deref(), Some("2"));
        assert_eq!(g.latest_version.as_deref(), Some("2"));
        assert_eq!(g.group.as_deref(), Some("finance"));
        assert_eq!(
            g.owner.as_deref(),
            Some("Finance team"),
            "the group's owner"
        );
        // column constraints, and the model-level primary key on the column it names
        let rules = ix.yaml_rules(o);
        let fk = rules.iter().find(|r| r.kind == "foreign_key").unwrap();
        assert_eq!(fk.columns, ["order_id", "revenue"]);
        assert_eq!(fk.fields, ["id", "amount"]);
        assert_eq!(fk.target_id.as_deref(), Some("model.p.stg"));
        assert_eq!(
            o.columns[0].constraints,
            ["not_null", "primary_key", "foreign_key"]
        );
        assert_eq!(
            o.columns[1].constraints,
            ["check: revenue >= 0", "foreign_key"]
        );

        // nothing user-set beyond materialized: no config block; meta.owner wins
        assert!(keys("model.p.stg").is_empty());
        let s = &ix.get("model.p.stg").unwrap().governance;
        assert_eq!(s.contract_enforced, Some(false));
        assert_eq!(s.access.as_deref(), Some("protected"));
        assert_eq!(s.owner.as_deref(), Some("ann"));
        assert_eq!(s.version, None);

        // seeds: their own keys; an empty unrendered_config means nothing was set
        assert_eq!(keys("seed.p.raw_orders"), ["column_types", "delimiter"]);
        assert!(keys("seed.p.plain").is_empty());
        let seed = ix.get("seed.p.raw_orders").unwrap();
        assert_eq!(
            seed.governance.access, None,
            "access and contract are for models"
        );
        assert_eq!(seed.governance.contract_enforced, None);
        assert!(seed.freshness.is_none());

        // sources: freshness goes to its own block, the rest of the config shows
        assert_eq!(keys("source.p.raw.orders"), ["event_time"]);
        let f = ix
            .get("source.p.raw.orders")
            .unwrap()
            .freshness
            .as_ref()
            .unwrap();
        assert_eq!(f.loaded_at_field.as_deref(), Some("_loaded_at"));
        assert_eq!(f.warn_after, Some(12.0 * 3600.0));
        assert_eq!(f.error_after, Some(2.0 * 86400.0));
    }

    #[test]
    fn downstream_models_count_distinct_models_at_any_depth() {
        let ix = fixture_index();
        let src = ix.ix("source.loupe_fixture.raw.raw_payments").unwrap();
        // raw_payments -> stg_payments -> orders
        assert_eq!(ix.downstream_models(src), 2);
    }

    #[test]
    fn layers() {
        assert_eq!(layer_of("staging/shop", "x"), "staging");
        assert_eq!(layer_of("", "stg_orders"), "staging");
        assert_eq!(layer_of("intermediate", "x"), "intermediate");
        assert_eq!(layer_of("", "int_x"), "intermediate");
        assert_eq!(layer_of("marts/finance", "x"), "marts");
        assert_eq!(layer_of("other", "orders"), "other");
    }
}
