//! Roots, classification and impact (plan Task 5, changes spec §1.4 to §1.6, D4 and D6): the
//! `Z052` ls parser, `classify`, `impact`, `selector` and `build_command`.

use crate::types::{
    ChangeKind, ChangeNode, ChangedFile, FileStatus, ImpactFlag, ImpactNode, TestCounts,
};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;

/// One row of `dbt ls --output json` (the keys asked for with `--output-keys`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LsRow {
    pub unique_id: String,
    pub resource_type: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub original_file_path: Option<String>,
    #[serde(default, deserialize_with = "version_string")]
    pub version: Option<String>,
}

/// dbt writes a model version as a number or a string; null when unversioned.
fn version_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// The ls rows from `--log-format json` output: `Z052` events carry each row as a JSON string
/// in `data.msg`. Other lines (and rows without a unique_id) are skipped.
pub fn parse_ls_events(stdout: &[String]) -> Vec<LsRow> {
    #[derive(Deserialize)]
    struct Ev {
        #[serde(default)]
        data: Data,
        #[serde(default)]
        info: Info,
    }
    #[derive(Deserialize, Default)]
    struct Data {
        #[serde(default)]
        msg: Option<String>,
    }
    #[derive(Deserialize, Default)]
    struct Info {
        #[serde(default)]
        code: String,
    }
    stdout
        .iter()
        .filter(|l| l.contains("Z052"))
        .filter_map(|l| serde_json::from_str::<Ev>(l).ok())
        .filter(|e| e.info.code == "Z052")
        .filter_map(|e| serde_json::from_str::<LsRow>(e.data.msg.as_deref()?).ok())
        .collect()
}

/// The two root calls (changes spec D4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LsKind {
    /// `state:modified` for models, seeds, sources and exposures.
    Modified,
    /// `state:modified.body` for snapshots (against prod every snapshot looks modified).
    SnapshotBody,
}

/// The keys every ls row carries (ruling 8). dbt 2.0.18 takes them space separated: a single
/// comma-joined value matches no key and every row prints as `{}`.
pub const OUTPUT_KEYS: [&str; 5] = [
    "unique_id",
    "resource_type",
    "name",
    "original_file_path",
    "version",
];

/// `dbt ls` args (before `final_args` adds `--log-format json` and `--target`).
pub fn ls_args(
    base_dir: &Path,
    target_path: &Path,
    log_dir: &Path,
    profiles_dir: Option<&Path>,
    kind: LsKind,
) -> Vec<String> {
    let (select, types): (&str, &[&str]) = match kind {
        LsKind::Modified => ("state:modified", &["model", "seed", "source", "exposure"]),
        LsKind::SnapshotBody => ("state:modified.body", &["snapshot"]),
    };
    let mut a: Vec<String> = vec!["ls".into(), "--select".into(), select.into()];
    a.push("--resource-type".into());
    a.extend(types.iter().map(|t| t.to_string()));
    a.extend([
        "--state".into(),
        base_dir.display().to_string(),
        "--output".into(),
        "json".into(),
        "--output-keys".into(),
    ]);
    a.extend(OUTPUT_KEYS.iter().map(|k| k.to_string()));
    a.extend([
        "--target-path".into(),
        target_path.display().to_string(),
        "--log-path".into(),
        log_dir.display().to_string(),
    ]);
    if let Some(p) = profiles_dir {
        a.push("--profiles-dir".into());
        a.push(p.display().to_string());
    }
    a
}

// ---- the slim manifest ----

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlimManifest {
    pub metadata: SlimMetadata,
    pub nodes: HashMap<String, SlimNode>,
    pub sources: HashMap<String, SlimNode>,
    pub exposures: HashMap<String, SlimNode>,
    /// unique_id -> the disabled definitions (dbt writes a list per id).
    pub disabled: HashMap<String, Vec<SlimNode>>,
    pub child_map: HashMap<String, Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlimMetadata {
    pub generated_at: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlimNode {
    pub description: Option<String>,
    pub constraints: serde_json::Value,
    pub contract: serde_json::Value,
    pub meta: serde_json::Value,
    pub test_metadata: serde_json::Value,
    pub attached_node: Option<String>,
    pub unrendered_config: serde_json::Value,
    pub unique_id: String,
    pub resource_type: String,
    pub name: Option<String>,
    pub original_file_path: Option<String>,
    /// e.g. "pkg://models/schema.yml": where YAML properties for the node live.
    pub patch_path: Option<String>,
    pub source_name: Option<String>,
    #[serde(deserialize_with = "version_string")]
    pub version: Option<String>,
    pub config: SlimConfig,
    pub columns: Option<HashMap<String, SlimColumn>>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SlimColumn {
    pub constraints: serde_json::Value,
    pub description: Option<String>,
    pub meta: serde_json::Value,
    pub tags: serde_json::Value,
    pub data_type: Option<String>,
}

/// Manifest declarations only. Renaming a column is indistinguishable from removing
/// one and adding another. An absent type is not evidence that a type changed.
pub(crate) fn column_changes(
    base: Option<&SlimNode>,
    current: Option<&SlimNode>,
) -> Vec<crate::types::ColumnChange> {
    let (Some(a), Some(b)) = (base, current) else {
        return vec![];
    };
    let old = a.columns.as_ref();
    let new = b.columns.as_ref();
    let names = old
        .into_iter()
        .chain(new)
        .flat_map(|m| m.keys())
        .collect::<BTreeSet<_>>();
    names
        .into_iter()
        .filter_map(|name| {
            let left = old.and_then(|m| m.get(name));
            let right = new.and_then(|m| m.get(name));
            let before = left
                .and_then(|c| c.data_type.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let after = right
                .and_then(|c| c.data_type.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let kind = match (left, right) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                _ if before
                    .zip(after)
                    .is_some_and(|(x, y)| !x.eq_ignore_ascii_case(y)) =>
                {
                    "retyped"
                }
                _ => return None,
            };
            Some(crate::types::ColumnChange {
                name: name.clone(),
                kind: kind.into(),
                before: before.map(String::from),
                after: after.map(String::from),
            })
        })
        .collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlimConfig {
    pub materialized: Option<String>,
}

impl SlimManifest {
    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }

    pub fn get(&self, id: &str) -> Option<&SlimNode> {
        self.nodes
            .get(id)
            .or_else(|| self.sources.get(id))
            .or_else(|| self.exposures.get(id))
    }

    fn is_disabled(&self, id: &str) -> bool {
        self.disabled.contains_key(id)
    }

    /// The data tests attached to a node (unit tests left out, as everywhere on the page).
    pub(crate) fn tests_of<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a str> + 'a {
        let owner_id = self
            .child_map
            .get_key_value(id)
            .map(|(key, _)| key.as_str());
        self.child_map
            .get(id)
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(move |c| {
                c.starts_with("test.")
                    && self
                        .nodes
                        .get(*c)
                        .and_then(|n| n.attached_node.as_deref())
                        .is_none_or(|owner| Some(owner) == owner_id)
            })
    }

    /// How a node's attached tests did in their latest local results.
    pub fn test_counts(&self, id: &str, status: impl Fn(&str) -> Option<String>) -> TestCounts {
        let mut c = TestCounts::default();
        for t in self.tests_of(id) {
            c.total += 1;
            if let Some(s) = status(t) {
                c.run += 1;
                if is_failing(&s) {
                    c.failing += 1;
                }
            }
        }
        c
    }
}

fn is_failing(status: &str) -> bool {
    matches!(status, "error" | "fail" | "runtime error")
}

impl SlimNode {
    fn name(&self) -> String {
        self.name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.unique_id.rsplit('.').next().unwrap_or("").to_string())
    }

    /// The patch file relative to the project (the `pkg://` part dropped).
    fn patch_file(&self) -> Option<&str> {
        self.patch_path
            .as_deref()
            .map(|p| p.split_once("://").map(|x| x.1).unwrap_or(p))
    }
}

/// Types that can be roots, and that count as deleted when only the base has them.
const ROOT_TYPES: [&str; 5] = ["model", "seed", "snapshot", "source", "exposure"];
const DELETABLE: [&str; 4] = ["model", "seed", "snapshot", "exposure"];
/// Types shown in the impact list (tests are counted, the rest is left out, D4).
const IMPACT_TYPES: [&str; 4] = ["model", "seed", "snapshot", "exposure"];

/// D6: `name`, `name.vN`, `source:src.table`, `exposure:name`.
pub fn selector(
    resource_type: &str,
    name: &str,
    source_name: Option<&str>,
    version: Option<&str>,
) -> String {
    match resource_type {
        "source" => format!("source:{}.{name}", source_name.unwrap_or("")),
        "exposure" => format!("exposure:{name}"),
        _ => match version {
            Some(v) => format!("{name}.v{v}"),
            None => name.to_string(),
        },
    }
}

/// The classified roots plus the selectors Build uses for the buildable ones.
#[derive(Debug, Default)]
pub struct Classified {
    pub roots: Vec<ChangeNode>,
    /// Selectors of added, modified and renamed roots, in `roots` order.
    pub selectors: Vec<String>,
}

// dbt ls does not report every YAML edit. Compare declarations, not the
// file timestamp: one schema file often describes dozens of unrelated nodes.
fn yaml_changes(base: &SlimManifest, current: &SlimManifest, id: &str) -> Vec<String> {
    let (a, b) = (base.get(id), current.get(id));
    let mut paths = std::collections::BTreeSet::new();
    if a.zip(b).is_none_or(|(a, b)| {
        a.columns != b.columns
            || a.constraints != b.constraints
            || a.description != b.description
            || a.meta != b.meta
            || a.contract != b.contract
            || a.unrendered_config != b.unrendered_config
    }) {
        for n in a.into_iter().chain(b) {
            if let Some(p) = n.patch_file().or(n.original_file_path.as_deref()) {
                paths.insert(p.to_owned());
            }
        }
    }
    for test in base.tests_of(id).chain(current.tests_of(id)) {
        let (old, new) = (base.get(test), current.get(test));
        if old.zip(new).is_none_or(|(l, r)| {
            l.test_metadata != r.test_metadata || l.unrendered_config != r.unrendered_config
        }) {
            for n in old.into_iter().chain(new) {
                if let Some(path) = &n.original_file_path {
                    paths.insert(path.clone());
                }
            }
        }
    }
    paths
        .into_iter()
        .filter(|p| p.ends_with(".yml") || p.ends_with(".yaml"))
        .collect()
}

fn change_rank(c: ChangeKind) -> u8 {
    match c {
        ChangeKind::Added | ChangeKind::Modified | ChangeKind::Renamed => 0,
        ChangeKind::Deleted => 1,
        ChangeKind::Disabled => 2,
    }
}

/// Changes spec §1.5. Roots from ls are *new* (not in the base) or *modified*; base-only nodes
/// are *disabled* (in the current manifest's `disabled`) or *deleted*. A deleted and a new node
/// whose files git reports as one `R` rename become one *renamed* row.
pub fn classify(
    roots: &[LsRow],
    base: &SlimManifest,
    current: &SlimManifest,
    git_files: Option<&[ChangedFile]>,
    status: impl Fn(&str) -> Option<String>,
) -> Classified {
    struct Row {
        node: ChangeNode,
        selector: Option<String>,
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut seen = HashSet::new();
    // Git comparisons have a definitive file list. Ignore differences caused by
    // rendered config or adapter defaults in files the user hasn't touched.
    let files = git_files.map(|files| {
        files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<HashSet<_>>()
    });
    let changed_yaml = |id: &str| {
        let mut paths = yaml_changes(base, current, id);
        if let Some(files) = &files {
            paths.retain(|p| files.contains(p.as_str()));
        }
        paths
    };
    let extra = current
        .nodes
        .values()
        .chain(current.sources.values())
        .chain(current.exposures.values())
        .filter(|n| {
            ROOT_TYPES.contains(&n.resource_type.as_str()) && base.get(&n.unique_id).is_some()
        })
        .filter(|n| !changed_yaml(&n.unique_id).is_empty())
        .map(|n| LsRow {
            unique_id: n.unique_id.clone(),
            resource_type: n.resource_type.clone(),
            name: n.name(),
            original_file_path: n.original_file_path.clone(),
            version: n.version.clone(),
        })
        .collect::<Vec<_>>();
    for r in roots.iter().chain(&extra) {
        if !ROOT_TYPES.contains(&r.resource_type.as_str()) || !seen.insert(r.unique_id.clone()) {
            continue;
        }
        let cur = current.get(&r.unique_id);
        let change = if current.is_disabled(&r.unique_id) && cur.is_none() {
            ChangeKind::Disabled
        } else if base.get(&r.unique_id).is_some() {
            ChangeKind::Modified
        } else {
            ChangeKind::Added
        };
        let name = if r.name.is_empty() {
            cur.map(SlimNode::name).unwrap_or_default()
        } else {
            r.name.clone()
        };
        let source_name = cur.and_then(|n| n.source_name.clone());
        let version = r.version.clone().or(cur.and_then(|n| n.version.clone()));
        let selector = (change != ChangeKind::Disabled).then(|| {
            selector(
                &r.resource_type,
                &name,
                source_name.as_deref(),
                version.as_deref(),
            )
        });
        rows.push(Row {
            node: ChangeNode {
                yaml_paths: changed_yaml(&r.unique_id),
                unique_id: r.unique_id.clone(),
                name,
                resource_type: r.resource_type.clone(),
                change,
                path: r
                    .original_file_path
                    .clone()
                    .or(cur.and_then(|n| n.original_file_path.clone())),
                renamed_from: None,
                column_changes: column_changes(base.get(&r.unique_id), cur),
                latest_status: status(&r.unique_id),
                tests: current.test_counts(&r.unique_id, &status),
            },
            selector,
        });
    }
    let mut base_only: Vec<&SlimNode> = base
        .nodes
        .values()
        .chain(base.exposures.values())
        .filter(|n| DELETABLE.contains(&n.resource_type.as_str()))
        .filter(|n| current.get(&n.unique_id).is_none() && !seen.contains(&n.unique_id))
        .collect();
    base_only.sort_by(|a, b| a.unique_id.cmp(&b.unique_id));
    for n in base_only {
        let change = if current.is_disabled(&n.unique_id) {
            ChangeKind::Disabled
        } else {
            ChangeKind::Deleted
        };
        rows.push(Row {
            node: ChangeNode {
                yaml_paths: changed_yaml(&n.unique_id),
                unique_id: n.unique_id.clone(),
                name: n.name(),
                resource_type: n.resource_type.clone(),
                change,
                path: n.original_file_path.clone(),
                renamed_from: None,
                column_changes: vec![],
                latest_status: status(&n.unique_id),
                tests: TestCounts::default(),
            },
            selector: None,
        });
    }
    // Renames: the deleted row's file is the rename's old path, the added row's its new path.
    for f in git_files
        .unwrap_or_default()
        .iter()
        .filter(|f| f.status == FileStatus::Renamed)
    {
        let Some(old) = f.old_path.as_deref() else {
            continue;
        };
        let del = rows.iter().position(|r| {
            r.node.change == ChangeKind::Deleted && r.node.path.as_deref() == Some(old)
        });
        let add = rows.iter().position(|r| {
            r.node.change == ChangeKind::Added && r.node.path.as_deref() == Some(f.path.as_str())
        });
        if let (Some(d), Some(a)) = (del, add) {
            rows[a].node.column_changes = column_changes(
                base.get(&rows[d].node.unique_id),
                current.get(&rows[a].node.unique_id),
            );
            rows[a].node.change = ChangeKind::Renamed;
            rows[a].node.renamed_from = Some(old.to_string());
            rows.remove(d);
        }
    }
    rows.sort_by(|a, b| {
        (change_rank(a.node.change), &a.node.name).cmp(&(change_rank(b.node.change), &b.node.name))
    });
    let mut out = Classified::default();
    for r in rows {
        if let Some(s) = r.selector {
            out.selectors.push(s);
        }
        out.roots.push(r.node);
    }
    out
}

/// Changed files that map to no root: neither a root's file, the YAML that patches it, nor the
/// file of a test attached to it (a changed test counts on its node, changes spec §1.4).
pub fn unmapped_files(
    files: &[ChangedFile],
    roots: &[ChangeNode],
    current: &SlimManifest,
    base: &SlimManifest,
) -> Vec<ChangedFile> {
    let mut mapped: HashSet<&str> = HashSet::new();
    for r in roots {
        if let Some(p) = r.path.as_deref() {
            mapped.insert(p);
        }
        if let Some(p) = r.renamed_from.as_deref() {
            mapped.insert(p);
        }
        mapped.extend(r.yaml_paths.iter().map(String::as_str));
        for m in [current, base] {
            for t in m.tests_of(&r.unique_id) {
                if let Some(p) = m.nodes.get(t).and_then(|t| t.original_file_path.as_deref()) {
                    if !p.ends_with(".yml") && !p.ends_with(".yaml") {
                        mapped.insert(p);
                    }
                }
            }
        }
    }
    files
        .iter()
        .filter(|f| {
            !mapped.contains(f.path.as_str())
                && !f.old_path.as_deref().is_some_and(|o| mapped.contains(o))
        })
        .cloned()
        .collect()
}

/// What the store knows per node, for the impact flags.
pub struct Local<'a> {
    /// Newest local status per node.
    pub status: &'a dyn Fn(&str) -> Option<String>,
    /// Nodes with a successful local result (`store::successful_nodes`).
    pub built: &'a HashMap<String, Option<String>>,
}

/// Changes spec §1.6: every node downstream of the roots (roots excluded) with its depth (the
/// shortest distance from any root) and *via* (every root it is reached from). Tests are
/// counted on their nodes; exposures reached are also listed on their own.
pub fn impact(
    current: &SlimManifest,
    roots: &[ChangeNode],
    local: &Local,
) -> (Vec<ImpactNode>, Vec<String>) {
    let starts: Vec<&ChangeNode> = roots
        .iter()
        .filter(|r| !matches!(r.change, ChangeKind::Deleted | ChangeKind::Disabled))
        .filter(|r| current.get(&r.unique_id).is_some())
        .collect();
    let root_ids: HashSet<&str> = starts.iter().map(|r| r.unique_id.as_str()).collect();
    let children = |id: &str| -> Vec<&str> {
        current
            .child_map
            .get(id)
            .map(|c| {
                c.iter()
                    .map(String::as_str)
                    .filter(|c| !c.starts_with("test.") && !c.starts_with("unit_test."))
                    .collect()
            })
            .unwrap_or_default()
    };

    // Shortest distance from any root: one BFS from all of them.
    let mut depth: HashMap<&str, u32> = HashMap::new();
    let mut q: VecDeque<&str> = VecDeque::new();
    for r in &starts {
        depth.insert(r.unique_id.as_str(), 0);
        q.push_back(r.unique_id.as_str());
    }
    while let Some(id) = q.pop_front() {
        let d = depth[id];
        for c in children(id) {
            if !depth.contains_key(c) {
                depth.insert(c, d + 1);
                q.push_back(c);
            }
        }
    }
    // Via: every root a node is reachable from.
    let mut via: HashMap<&str, BTreeSet<String>> = HashMap::new();
    for r in &starts {
        let mut seen: HashSet<&str> = HashSet::from([r.unique_id.as_str()]);
        let mut q = VecDeque::from([r.unique_id.as_str()]);
        while let Some(id) = q.pop_front() {
            for c in children(id) {
                if seen.insert(c) {
                    via.entry(c).or_default().insert(r.name.clone());
                    q.push_back(c);
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut exposures = Vec::new();
    for (id, d) in &depth {
        if root_ids.contains(id) {
            continue;
        }
        let Some(n) = current.get(id) else { continue };
        if !IMPACT_TYPES.contains(&n.resource_type.as_str()) {
            continue;
        }
        let tests = current.test_counts(id, local.status);
        let latest = (local.status)(id);
        let mat = n.config.materialized.clone();
        let mut flags = Vec::new();
        if latest.as_deref().is_some_and(is_failing) || tests.failing > 0 {
            flags.push(ImpactFlag::Failing);
        }
        if mat.as_deref() == Some("incremental") {
            flags.push(ImpactFlag::Incremental);
        }
        let is_exposure = n.resource_type == "exposure";
        if tests.total == 0 && !is_exposure {
            flags.push(ImpactFlag::Untested);
        }
        if is_exposure {
            flags.push(ImpactFlag::Exposure);
            exposures.push(id.to_string());
        }
        if !is_exposure && mat.as_deref() != Some("ephemeral") && !local.built.contains_key(*id) {
            flags.push(ImpactFlag::NotBuilt);
        }
        out.push(ImpactNode {
            unique_id: id.to_string(),
            name: n.name(),
            resource_type: n.resource_type.clone(),
            materialization: mat,
            depth: *d,
            via: via
                .get(id)
                .map(|v| v.iter().cloned().collect())
                .unwrap_or_default(),
            tests,
            latest_status: latest,
            flags,
        });
    }
    out.sort_by(|a, b| (a.depth, &a.name).cmp(&(b.depth, &b.name)));
    exposures.sort();
    (out, exposures)
}

/// The Build command as the command bar shows it (D5, D6): `build -s <selectors>`, each with a
/// `+` for Build impacted, plus `--defer --favor-state --state <folder>` when deferring.
pub fn build_args(selectors: &[String], impacted: bool, defer: Option<&Path>) -> Vec<String> {
    let mut a: Vec<String> = vec!["build".into(), "-s".into()];
    a.extend(
        selectors
            .iter()
            .map(|s| if impacted { format!("{s}+") } else { s.clone() }),
    );
    if let Some(d) = defer {
        a.extend(defer_args(d));
    }
    a
}

fn defer_args(state: &Path) -> [String; 4] {
    [
        "--defer".into(),
        "--favor-state".into(),
        "--state".into(),
        state.display().to_string(),
    ]
}

pub fn build_command(selectors: &[String], impacted: bool, defer: Option<&Path>) -> String {
    shell_words::join(build_args(selectors, impacted, defer))
}

/// What "with defer" adds to the Build commands, quoted as the command bar shows it.
pub fn defer_flags(state: &Path) -> String {
    shell_words::join(defer_args(state))
}

/// The impacted set as one selector against the base manifest folder, for Copy selector.
pub fn state_selector(base_dir: &Path) -> String {
    shell_words::join([
        "state:modified+".to_string(),
        "--state".into(),
        base_dir.display().to_string(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture_lines(name: &str) -> Vec<String> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    #[test]
    fn declared_columns_distinguish_renames_and_missing_types() {
        let base = manifest(json!({"nodes":{"model.p.a":{"columns":{
            "old": {}, "amount":{"data_type":"int"}, "id":{"data_type":"INT"},
            "unknown":{}
        }}}}));
        let current = manifest(json!({"nodes":{"model.p.a":{"columns":{
            "new": {}, "amount":{"data_type":"decimal"}, "id":{"data_type":"int"},
            "unknown":{"data_type":"int"}
        }}}}));
        let c = classify(&[ls("model.p.a", "a.sql")], &base, &current, None, |_| None);
        let changes = &c.roots[0].column_changes;
        assert_eq!(
            changes
                .iter()
                .map(|x| (x.name.as_str(), x.kind.as_str()))
                .collect::<Vec<_>>(),
            [("amount", "retyped"), ("new", "added"), ("old", "removed")]
        );
    }

    #[test]
    fn z052_parser_on_recorded_ls() {
        let rows = parse_ls_events(&fixture_lines("ls_state_modified.log"));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].unique_id, "model.loupe_fixture.new_model");
        assert_eq!(rows[0].name, "new_model");
        assert_eq!(rows[0].resource_type, "model");
        assert_eq!(
            rows[0].original_file_path.as_deref(),
            Some("models/marts/new_model.sql")
        );
        assert_eq!(rows[0].version, None);
        assert_eq!(rows[1].unique_id, "model.loupe_fixture.stg_orders");
        // `{}` rows (unknown keys) and other events are skipped
        let lines = vec![
            r#"{"data":{"msg":"{}"},"info":{"code":"Z052"}}"#.to_string(),
            r#"{"data":{"msg":"{\"unique_id\":\"model.p.v\",\"resource_type\":\"model\",\"name\":\"v\",\"version\":2}"},"info":{"code":"Z052"}}"#.to_string(),
            r#"{"data":{"msg":"Z052 lookalike"},"info":{"code":"A001"}}"#.to_string(),
        ];
        let rows = parse_ls_events(&lines);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version.as_deref(), Some("2"));
    }

    #[test]
    fn ls_args_per_kind() {
        let a = ls_args(
            Path::new("/b"),
            Path::new("/t"),
            Path::new("/l"),
            None,
            LsKind::Modified,
        );
        let s = a.join(" ");
        assert!(s.starts_with("ls --select state:modified --resource-type model seed source exposure --state /b --output json --output-keys unique_id resource_type name original_file_path version --target-path /t --log-path /l"));
        let a = ls_args(
            Path::new("/b"),
            Path::new("/t"),
            Path::new("/l"),
            Some(Path::new("/p")),
            LsKind::SnapshotBody,
        );
        let s = a.join(" ");
        assert!(s.contains("--select state:modified.body --resource-type snapshot --state"));
        assert!(s.ends_with("--profiles-dir /p"));
    }

    fn node(id: &str, file: &str) -> serde_json::Value {
        let rtype = id.split('.').next().unwrap();
        let name = id.rsplit('.').next().unwrap();
        json!({"unique_id": id, "resource_type": rtype, "name": name,
               "original_file_path": file, "config": {"materialized": "table"}})
    }

    fn manifest(v: serde_json::Value) -> SlimManifest {
        serde_json::from_value(v).unwrap()
    }

    fn ls(id: &str, file: &str) -> LsRow {
        LsRow {
            unique_id: id.into(),
            resource_type: id.split('.').next().unwrap().into(),
            name: id.rsplit('.').next().unwrap().into(),
            original_file_path: Some(file.into()),
            version: None,
        }
    }

    #[test]
    fn classification_cases() {
        let base = manifest(json!({"nodes": {
            "model.p.kept": node("model.p.kept", "models/kept.sql"),
            "model.p.gone": node("model.p.gone", "models/gone.sql"),
            "model.p.off": node("model.p.off", "models/off.sql"),
            "model.p.old_name": node("model.p.old_name", "models/old_name.sql"),
            "test.p.t1": node("test.p.t1", "models/schema.yml"),
        }}));
        let current = manifest(json!({
            "nodes": {
                "model.p.kept": node("model.p.kept", "models/kept.sql"),
                "model.p.fresh": node("model.p.fresh", "models/fresh.sql"),
                "model.p.new_name": node("model.p.new_name", "models/new_name.sql"),
            },
            "disabled": {"model.p.off": [node("model.p.off", "models/off.sql")]}
        }));
        let roots = vec![
            ls("model.p.kept", "models/kept.sql"),
            ls("model.p.fresh", "models/fresh.sql"),
            ls("model.p.new_name", "models/new_name.sql"),
            ls("test.p.t2", "x"), // tests are never roots
        ];
        let renames = vec![ChangedFile {
            status: FileStatus::Renamed,
            path: "models/new_name.sql".into(),
            old_path: Some("models/old_name.sql".into()),
        }];
        let c = classify(&roots, &base, &current, Some(&renames), |id| {
            (id == "model.p.kept").then(|| "success".to_string())
        });
        let got: Vec<(&str, ChangeKind)> = c
            .roots
            .iter()
            .map(|r| (r.name.as_str(), r.change))
            .collect();
        assert_eq!(
            got,
            vec![
                ("fresh", ChangeKind::Added),
                ("kept", ChangeKind::Modified),
                ("new_name", ChangeKind::Renamed),
                ("gone", ChangeKind::Deleted),
                ("off", ChangeKind::Disabled),
            ]
        );
        let renamed = &c.roots[2];
        assert_eq!(renamed.renamed_from.as_deref(), Some("models/old_name.sql"));
        assert_eq!(c.roots[1].latest_status.as_deref(), Some("success"));
        assert_eq!(c.selectors, vec!["fresh", "kept", "new_name"]);

        // without the git rename it stays a delete plus an add
        let c = classify(&roots, &base, &current, None, |_| None);
        assert!(c
            .roots
            .iter()
            .any(|r| r.name == "old_name" && r.change == ChangeKind::Deleted));
        assert!(c
            .roots
            .iter()
            .any(|r| r.name == "new_name" && r.change == ChangeKind::Added));
    }

    #[test]
    fn yaml_only_changes_are_scoped_to_the_owner() {
        let mut a = node("model.p.a", "models/a.sql");
        let mut b = node("model.p.b", "models/b.sql");
        a["patch_path"] = json!("p://models/schema.yml");
        b["patch_path"] = a["patch_path"].clone();
        let base = json!({"nodes":{"model.p.a":a,"model.p.b":b}});
        let mut edited = base.clone();
        edited["nodes"]["model.p.a"]["constraints"] =
            json!([{"type":"primary_key","columns":["id"]}]);
        let files = [ChangedFile {
            status: FileStatus::Modified,
            path: "models/schema.yml".into(),
            old_path: None,
        }];
        let check = |m| {
            classify(
                &[],
                &manifest(base.clone()),
                &manifest(m),
                Some(&files),
                |_| None,
            )
        };
        assert!(classify(
            &[],
            &manifest(base.clone()),
            &manifest(edited.clone()),
            Some(&[]),
            |_| None
        )
        .roots
        .is_empty());
        let changes = check(edited);
        assert_eq!(changes.selectors, ["a"]);
        assert_eq!(changes.roots[0].yaml_paths, ["models/schema.yml"]);
        let mut rel = base.clone();
        rel["nodes"]["test.p.rel"] = json!({"resource_type":"test","attached_node":"model.p.a","original_file_path":"models/schema.yml","test_metadata":{"name":"relationships"}});
        rel["child_map"] = json!({"model.p.a":["test.p.rel"],"model.p.b":["test.p.rel"]});
        assert_eq!(check(rel).selectors, ["a"]);
    }

    #[test]
    fn unmapped_files_skip_root_files_and_patches() {
        let mut n = node("model.p.a", "models/a.sql");
        n["patch_path"] = json!("p://models/schema.yml");
        let current = manifest(json!({
            "nodes": {
                "model.p.a": n,
                "model.p.b": node("model.p.b", "models/b.sql"),
                "test.p.a_ok": node("test.p.a_ok", "data-tests/a_ok.sql"),
                "test.p.b_ok": node("test.p.b_ok", "data-tests/b_ok.sql"),
            },
            "child_map": {"model.p.a": ["test.p.a_ok"], "model.p.b": ["test.p.b_ok"]}
        }));
        let roots = classify(
            &[ls("model.p.a", "models/a.sql")],
            &SlimManifest::default(),
            &current,
            None,
            |id| (id == "test.p.a_ok").then(|| "fail".to_string()),
        )
        .roots;
        assert_eq!(
            roots[0].tests,
            TestCounts {
                total: 1,
                failing: 1,
                run: 1
            }
        );
        let f = |p: &str| ChangedFile {
            status: FileStatus::Modified,
            path: p.into(),
            old_path: None,
        };
        let files = vec![
            f("models/a.sql"),
            f("models/schema.yml"),
            f("models/b.sql"),
            f("data-tests/a_ok.sql"),
            f("data-tests/b_ok.sql"),
            f("README.md"),
        ];
        let un = unmapped_files(&files, &roots, &current, &SlimManifest::default());
        // a's test counts on a; b is no root, so its test stays unmapped
        assert_eq!(
            un.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec!["models/b.sql", "data-tests/b_ok.sql", "README.md"]
        );
    }

    #[test]
    fn impact_depth_via_tests_and_flags() {
        // a -> b -> c -> exp ; a -> c ; b is also a root ; c has a test ; d ephemeral under b
        let mut c = node("model.p.c", "c.sql");
        c["config"]["materialized"] = json!("incremental");
        let mut d = node("model.p.d", "d.sql");
        d["config"]["materialized"] = json!("ephemeral");
        let current = manifest(json!({
            "nodes": {
                "model.p.a": node("model.p.a", "a.sql"),
                "model.p.b": node("model.p.b", "b.sql"),
                "model.p.c": c,
                "model.p.d": d,
                "test.p.t": node("test.p.t", "s.yml"),
            },
            "exposures": {"exposure.p.dash": {"unique_id": "exposure.p.dash",
                "resource_type": "exposure", "name": "dash"}},
            "child_map": {
                "model.p.a": ["model.p.b", "model.p.c"],
                "model.p.b": ["model.p.c", "model.p.d"],
                "model.p.c": ["exposure.p.dash", "test.p.t"],
                "model.p.d": [],
            }
        }));
        let roots = classify(
            &[ls("model.p.a", "a.sql"), ls("model.p.b", "b.sql")],
            &current,
            &current,
            None,
            |_| None,
        )
        .roots;
        let built = HashMap::from([("model.p.c".to_string(), None)]);
        let status = |id: &str| (id == "model.p.c").then(|| "error".to_string());
        let (imp, exps) = impact(
            &current,
            &roots,
            &Local {
                status: &status,
                built: &built,
            },
        );
        let by = |n: &str| imp.iter().find(|i| i.name == n).unwrap();
        assert_eq!(imp.len(), 3, "roots excluded: c, d, dash");
        let c = by("c");
        assert_eq!(c.depth, 1);
        assert_eq!(c.via, vec!["a", "b"]);
        assert_eq!(
            c.tests,
            TestCounts {
                total: 1,
                failing: 0,
                run: 0
            }
        );
        assert_eq!(c.flags, vec![ImpactFlag::Failing, ImpactFlag::Incremental]);
        let d = by("d");
        assert_eq!(d.via, vec!["a", "b"]);
        assert_eq!(
            d.flags,
            vec![ImpactFlag::Untested],
            "ephemeral is never notBuilt"
        );
        let dash = by("dash");
        assert_eq!(dash.depth, 2);
        assert_eq!(dash.flags, vec![ImpactFlag::Exposure]);
        assert_eq!(exps, vec!["exposure.p.dash"]);
        assert!(imp.windows(2).all(|w| w[0].depth <= w[1].depth));
    }

    #[test]
    fn a_failing_test_marks_its_node_failing() {
        let current = manifest(json!({
            "nodes": {
                "model.p.a": node("model.p.a", "a.sql"),
                "model.p.b": node("model.p.b", "b.sql"),
                "test.p.t1": node("test.p.t1", "s.yml"),
                "test.p.t2": node("test.p.t2", "s.yml"),
            },
            "child_map": {"model.p.a": ["model.p.b"], "model.p.b": ["test.p.t1", "test.p.t2"]}
        }));
        let roots = classify(
            &[ls("model.p.a", "a.sql")],
            &current,
            &current,
            None,
            |_| None,
        )
        .roots;
        let status = |id: &str| match id {
            "model.p.b" => Some("success".to_string()),
            "test.p.t1" => Some("fail".to_string()),
            _ => None,
        };
        let built = HashMap::from([("model.p.b".to_string(), None)]);
        let (imp, _) = impact(
            &current,
            &roots,
            &Local {
                status: &status,
                built: &built,
            },
        );
        assert_eq!(
            imp[0].tests,
            TestCounts {
                total: 2,
                failing: 1,
                run: 1
            }
        );
        assert_eq!(imp[0].flags, vec![ImpactFlag::Failing]);
    }

    #[test]
    fn not_built_flag() {
        let current = manifest(json!({
            "nodes": {"model.p.a": node("model.p.a", "a.sql"), "model.p.b": node("model.p.b", "b.sql")},
            "child_map": {"model.p.a": ["model.p.b"]}
        }));
        let roots = classify(
            &[ls("model.p.a", "a.sql")],
            &current,
            &current,
            None,
            |_| None,
        )
        .roots;
        let none = |_: &str| None;
        let (imp, _) = impact(
            &current,
            &roots,
            &Local {
                status: &none,
                built: &HashMap::new(),
            },
        );
        assert_eq!(
            imp[0].flags,
            vec![ImpactFlag::Untested, ImpactFlag::NotBuilt]
        );
    }

    #[test]
    fn selectors_per_type() {
        assert_eq!(selector("model", "orders", None, None), "orders");
        assert_eq!(selector("model", "orders", None, Some("2")), "orders.v2");
        assert_eq!(selector("seed", "raw", None, None), "raw");
        assert_eq!(selector("snapshot", "snap", None, None), "snap");
        assert_eq!(
            selector("source", "payments", Some("raw"), None),
            "source:raw.payments"
        );
        assert_eq!(selector("exposure", "dash", None, None), "exposure:dash");
    }

    #[test]
    fn build_commands_and_defer() {
        let s = vec!["a".to_string(), "source:raw.p".to_string()];
        assert_eq!(build_command(&s, false, None), "build -s a source:raw.p");
        assert_eq!(build_command(&s, true, None), "build -s a+ source:raw.p+");
        let d = build_command(&s, true, Some(Path::new("/prod state")));
        assert_eq!(
            d,
            "build -s a+ source:raw.p+ --defer --favor-state --state '/prod state'"
        );
        assert!(!build_command(&s, true, None).contains("--defer"));
        // the page appends the flags to the no-defer command: the same as the deferred one
        assert_eq!(
            format!(
                "{} {}",
                build_command(&s, true, None),
                defer_flags(Path::new("/prod state"))
            ),
            d
        );
        assert_eq!(
            state_selector(Path::new("/b/target")),
            "state:modified+ --state /b/target"
        );
    }
}
