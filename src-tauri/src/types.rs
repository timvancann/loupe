//! The UI contract: every type a Tauri command returns or an event carries.
//! Mirrored by hand in `src/lib/api.ts`; change both together.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type ProjectId = i64;
pub type RunId = i64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodingAgent {
    Codex,
    Claude,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentReport {
    pub summary: String,
    pub evidence: String,
    pub next_step: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct QueryContext {
    pub adapter: String,
    pub total: usize,
    pub assets: Vec<String>,
}

#[derive(Deserialize)]
pub struct QueryRequest {
    pub question: String,
    pub context: QueryContext,
    pub descriptions: bool,
    pub agent: CodingAgent,
    pub model: String,
    pub request: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryDraft {
    pub title: String,
    pub sql: String,
    pub assumptions: String,
}

#[derive(Serialize)]
pub struct Investigation {
    pub clients: Vec<CodingAgent>,
    pub prompt: String,
    pub project: String,
}

/// dbt's status words: running, success, error, fail, warn, pass, skipped.
pub type Status = String;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DbtInfo {
    pub found: bool,
    /// The binary loupe runs (or looked for).
    pub path: String,
    pub version: Option<String>,
    /// "oss" | "full" | "unknown"
    pub flavour: String,
    /// Written for the user, with the fix, e.g. "dbt not found at …/.venv/bin/dbt. Run `uv sync` in …"
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub path: String,
    pub dbt: DbtInfo,
    pub running: bool,
    pub latest_run: Option<RunSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDetail {
    pub project: Project,
    pub targets: Vec<String>,
    /// The chosen target; None = dbt's default.
    pub target: Option<String>,
    pub default_target: Option<String>,
    pub adapter: Option<String>,
    pub defer_path: Option<String>,
    pub defer_enabled: bool,
    /// RFC 3339, from manifest metadata.generated_at
    pub manifest_parsed_at: Option<String>,
    pub counts: BTreeMap<String, u32>,
    /// e.g. no manifest yet: "No manifest yet. Run `dbt parse`."
    pub index_error: Option<String>,
    /// The last automatic parse failed: dbt's error text.
    pub parse_error: Option<String>,
    /// `profile:` from dbt_project.yml.
    pub profile: Option<String>,
    /// None when the project doesn't declare dbt-score.
    pub dbt_score: Option<ScoreSummary>,
}

/// dbt-score for the whole project. Present only when the project declares it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScoreSummary {
    /// None until the first report (or when every run so far failed).
    pub score: Option<f64>,
    pub pass: Option<bool>,
    pub fail_project_under: Option<f64>,
    pub fail_any_item_under: Option<f64>,
    /// Items under fail_any_item_under or not passing.
    pub failing_items: u32,
    /// Items with at least one rule that isn't OK (failing ones included).
    pub items_with_findings: u32,
    pub items: u32,
    /// RFC 3339; when the shown report was computed.
    pub computed_at: Option<String>,
    pub running: bool,
    /// The latest run failed: dbt-score's error (stderr tail). The previous report, if any, stays.
    pub error: Option<String>,
    /// Failing items first, then the lowest scores among items with findings; max 12.
    pub findings: Vec<ScoreItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScoreItem {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub score: f64,
    pub failing: bool,
    /// Display names of the rules that aren't OK.
    pub rules: Vec<String>,
}

/// dbt-score for one node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeScore {
    pub score: f64,
    pub pass: bool,
    /// Under fail_any_item_under, or not passing.
    pub failing: bool,
    /// Rules that aren't OK first (rule errors, then by severity), then the passing ones.
    pub rules: Vec<ScoreRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScoreRule {
    /// Full rule id, e.g. "dbt_score_rules.models.naming"
    pub id: String,
    /// Last dotted segment of the id.
    pub name: String,
    /// dbt-score's word, uppercased: OK, WARN, ERR, ...
    pub result: String,
    pub severity: Option<String>,
    pub message: Option<String>,
    pub ok: bool,
    /// The rule raised an exception (ERR).
    pub errored: bool,
}

/// A file from the project root shown on the project home (README.md, dbt_project.yml,
/// profiles.yml only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub name: String,
    pub content: String,
    /// How many secret values were replaced by a placeholder (profiles.yml).
    pub masked: u32,
    /// The file was larger than loupe shows and was cut.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttentionItem {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub status: Status,
    pub completed_at: Option<String>,
    pub message: Option<String>,
    /// Tests: the failing row count.
    pub failures: Option<u32>,
    /// The run that produced this result, for the link to it.
    pub run_id: Option<RunId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentEdit {
    /// Relative to the project folder.
    pub path: String,
    pub unique_id: Option<String>,
    pub saved_at: String,
    /// "pending" | "parsed" | "error"
    pub parse_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHome {
    pub attention: Vec<AttentionItem>,
    pub recent_edits: Vec<RecentEdit>,
    pub recent_runs: Vec<RunSummary>,
    /// None when the project doesn't declare dbt-score.
    pub dbt_score: Option<ScoreSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TreeItem {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    /// Folder path inside its resource path, e.g. "marts/finance" ("" at the root).
    pub folder: String,
    pub package_name: String,
    pub status: Option<Status>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    /// original_file_path, to tell same-named nodes apart
    pub path: Option<String>,
    /// "name" | "column" | "description" | "command" (runs)
    pub matched: String,
    pub column: Option<String>,
    /// The matched text with some context (for column and description hits).
    pub snippet: Option<String>,
    /// Tests: the node the test is attached to, where its result is shown.
    pub parent: Option<String>,
    /// Runs (resource_type "run"): the run's id.
    pub run_id: Option<RunId>,
    /// Runs: when it started (RFC 3339), for "2h ago".
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: Option<String>,
    pub description: String,
    /// Short test names, e.g. "not_null", "unique", "relationships"
    pub tests: Vec<String>,
    pub meta: Meta,
    /// Declared constraints on this column, column and model level: "not_null",
    /// "primary_key", "check: amount >= 0".
    pub constraints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestInfo {
    pub unique_id: String,
    pub name: String,
    /// "data" | "unit"
    pub kind: String,
    pub column: Option<String>,
    pub status: Option<Status>,
    pub meta: Meta,
    /// From the latest local result.
    pub message: Option<String>,
    /// Failing rows in the latest local result.
    pub failures: Option<u32>,
    /// The run of the latest local result.
    pub last_run_id: Option<RunId>,
    /// The compiled test SQL from the current compile in the project's target folder.
    pub compiled_sql: Option<String>,
    /// Why `compiled_sql` is missing, written for the user (data tests only).
    pub compiled_sql_missing: Option<String>,
    /// unique, not_null, accepted_values and relationships: a query for the flagged rows
    /// themselves. None for other tests.
    pub failing_rows_sql: Option<String>,
    /// Generic data tests: the test's short name ("not_null", "unique"); None otherwise.
    pub test_name: Option<String>,
    /// The unique id of the node whose column `column` names; None when that is ambiguous.
    pub attached_node: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeStatus {
    pub status: Status,
    pub execution_time: Option<f64>,
    pub completed_at: Option<String>,
    pub run_id: Option<RunId>,
    pub message: Option<String>,
    /// Tests: failing rows.
    pub failures: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeDetail {
    pub rules: Vec<YamlRule>,
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub materialized: Option<String>,
    pub package_name: String,
    /// original_file_path, relative to the project folder
    pub path: Option<String>,
    /// database.schema.alias when known
    pub relation: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub raw_code: Option<String>,
    pub compiled_code: Option<String>,
    pub compiled_at: Option<String>,
    pub compiled_stale: bool,
    pub columns: Vec<ColumnInfo>,
    pub tests: Vec<TestInfo>,
    pub latest: Option<NodeStatus>,
    pub parents: Vec<NodeRef>,
    pub children: Vec<NodeRef>,
    /// Snapshots: the config keys the user set (strategy, unique_key, ...), snapshot keys
    /// first. Empty for other resource types.
    pub config: Vec<ConfigEntry>,
    /// Exposures: what the YAML declares. depends_on is `parents`.
    pub exposure: Option<ExposureInfo>,
    pub meta: Meta,
    /// None when dbt-score isn't declared or has no result for this node.
    pub dbt_score: Option<NodeScore>,
    /// Tests: the node the test is attached to, whose Tests section shows its result.
    pub test_of: Option<String>,
    /// Models: "private" | "protected" | "public".
    pub access: Option<String>,
    /// Models: whether the contract is enforced; None for resources without contracts.
    pub contract_enforced: Option<bool>,
    pub version: Option<String>,
    pub latest_version: Option<String>,
    pub group: Option<String>,
    /// meta.owner, else the group's owner (name, or email).
    pub owner: Option<String>,
    /// Sources: freshness config and reach.
    pub source: Option<SourceInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub loaded_at_field: Option<String>,
    /// Seconds.
    pub warn_after: Option<f64>,
    /// Seconds.
    pub error_after: Option<f64>,
    /// Distinct models downstream, at any depth.
    pub downstream_models: u32,
}

/// Test results of a node's attached tests, from the latest local results.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestCounts {
    pub total: u32,
    /// Latest result fail or error.
    pub failing: u32,
    /// Has a latest result at all.
    pub run: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEntry {
    pub key: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExposureInfo {
    pub label: Option<String>,
    /// dashboard | notebook | analysis | ml | application
    pub exposure_type: Option<String>,
    pub maturity: Option<String>,
    pub owner_name: Option<String>,
    pub owner_email: Option<String>,
    pub url: Option<String>,
}

/// A `meta` object as declared in YAML (merged with `config.meta`); empty when none.
pub type Meta = serde_json::Map<String, serde_json::Value>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeRef {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub status: Option<Status>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub materialized: Option<String>,
    pub status: Option<Status>,
    /// "staging" | "intermediate" | "marts" | "other"
    pub layer: String,
    pub has_hidden_parents: bool,
    pub has_hidden_children: bool,
    pub columns: Vec<String>,
    /// dbt-score: Some(true) failing, Some(false) passing, None not scored (or not declared).
    pub score_failing: Option<bool>,
    /// The node's own tests (the tests lens).
    pub tests: TestCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lineage {
    pub nodes: Vec<GraphNode>,
    /// [parent, child]; tests excluded
    pub edges: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnEdge {
    pub parent_node: String,
    pub parent_column: String,
    pub child_node: String,
    pub child_column: String,
    /// passthrough | rename | transformation (dbt's word, lowercased)
    pub evolution: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnConsumer {
    pub node: String,
    pub column: String,
    pub tests: Vec<String>,
    /// These depend on the model. Exposure definitions don't establish column use.
    pub exposures: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnLineage {
    /// Starting column followed by downstream columns in breadth-first order.
    pub consumers: Vec<ColumnConsumer>,
    pub available: bool,
    pub reason: Option<String>,
    /// Transitive, both directions from (uniqueId, column)
    pub edges: Vec<ColumnEdge>,
    /// No lineage and the latest Refresh lineage run failed: that run.
    pub failed_run: Option<RunId>,
    /// The key dbt error line from that run (a panic, or the first error event).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    /// Live only. Identifies builds started from Changes across page reloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_build: Option<BuildWhich>,
    pub id: RunId,
    pub project_id: ProjectId,
    pub command: String,
    pub target: Option<String>,
    pub deferred: bool,
    /// "queued" | "running" | "success" | "error" | "cancelled"
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// by node status, e.g. {"success": 198, "error": 2, "skipped": 12}
    pub counts: BTreeMap<String, u32>,
    /// Nodes this run will execute, when known
    pub total: Option<u32>,
    /// "local" for runs loupe started (or found in target/), else the artifact location's name.
    pub source: String,
    /// Imported runs only: dbt's git_sha from the invocation.
    pub git_sha: Option<String>,
    /// Imported runs only: dbt's git_branch from the invocation.
    pub git_branch: Option<String>,
    /// The first node that errored or failed, by completion time.
    pub first_failure: Option<FailureRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FailureRef {
    pub unique_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveRun {
    pub summary: RunSummary,
    /// uniqueId -> status
    pub nodes: BTreeMap<String, Status>,
    pub log_tail: Vec<String>,
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeResult {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub status: Status,
    pub thread: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub execution_time: Option<f64>,
    pub message: Option<String>,
    /// Tests: failing rows (run_results `failures`).
    pub failures: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunDetail {
    pub summary: RunSummary,
    pub results: Vec<NodeResult>,
    pub log: Vec<String>,
    pub critical_path: Vec<String>,
    pub git_commit: Option<String>,
    /// Per errored or failed model, snapshot or seed: this run's skipped nodes downstream of it,
    /// by unique id. Absent when none are.
    pub skipped_downstream: BTreeMap<String, Vec<String>>,
    /// Per log line, the node its event was about; empty for runs stored before loupe kept it.
    pub log_nodes: Vec<Option<String>>,
    /// Local runs: loupe's copy of this run's manifest and run_results, for `--state`.
    pub state_path: Option<String>,
    /// The parsed log (ruling 13); empty for runs stored before loupe kept it, which show `log`.
    #[serde(default)]
    pub log_lines: Vec<LogLine>,
    /// Query id, rows and bytes per node, where known (ruling 15).
    #[serde(default)]
    pub costs: BTreeMap<String, NodeCost>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeHistoryEntry {
    pub run_started_at: Option<String>,
    pub run_id: RunId,
    pub command: String,
    pub status: Status,
    pub execution_time: Option<f64>,
    pub completed_at: Option<String>,
    /// The run's source: "local" or an artifact location's name.
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub target: Option<String>,
    pub ran_at: String,
    pub defer_path: Option<String>,
    /// Relation in the index at preview time, not necessarily a materialized table.
    pub relation: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub elapsed_ms: u64,
    /// The rows filled the limit, so there may be more ("first 100 rows").
    pub truncated: bool,
    /// The limit the query ran with.
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RefName {
    /// "ref" | "source"
    pub kind: String,
    /// model name, or "source_name.table_name"
    pub name: String,
    /// Columns from the index (manifest, catalog), for column completion.
    pub columns: Vec<RefColumn>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RefColumn {
    pub name: String,
    pub data_type: Option<String>,
}

/// One SQL editor's `dbt show` slot (ruling 6): a new show for the same editor cancels the
/// previous one, and Cancel stops it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ShowEditor {
    /// The SQL page.
    Sql,
    /// The SQL page's Compiled toggle (`dbt compile --inline`).
    Compile,
    /// A model page's Data tab.
    Preview,
}

impl ShowEditor {
    pub fn dir_name(self) -> &'static str {
        match self {
            ShowEditor::Sql => "sql",
            ShowEditor::Compile => "compile",
            ShowEditor::Preview => "preview",
        }
    }
}

/// A console query as the SQL page's history lists it, newest first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueryHistoryEntry {
    pub sql: String,
    /// When it last ran.
    pub ran_at: String,
    /// None when it failed before dbt returned (or for queries from before loupe kept it).
    pub elapsed_ms: Option<u64>,
    /// None when the query failed.
    pub rows: Option<u64>,
    /// The rows filled the limit, so `rows` is a lower bound ("100+ rows").
    pub truncated: bool,
}

/// Everything the command bar completes from, in one call.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Completions {
    /// Models, seeds, snapshots, analyses, sources and exposures.
    pub nodes: Vec<CompletionNode>,
    pub tags: Vec<String>,
    /// Folders holding project files, relative to the project, e.g. "models/marts/finance".
    pub folders: Vec<String>,
    pub packages: Vec<String>,
    pub materializations: Vec<String>,
    /// Names from selectors.yml.
    pub selectors: Vec<String>,
    /// Macro names for run-operation.
    pub macros: Vec<String>,
    /// Targets from profiles.yml.
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompletionNode {
    pub name: String,
    pub resource_type: String,
    pub path: Option<String>,
    /// What to type to select it: the name, `source:src.table` or `exposure:name`.
    pub selector: String,
}

// ---- Changes (plan Task 2, changes spec §1 and §2) ----

/// What the Changes page compares the working tree with (changes spec D2).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ChangeBaseKind {
    /// HEAD.
    Uncommitted,
    /// The merge base with the default branch. The default when nothing is stored.
    #[default]
    Branch,
    /// The defer folder's manifest.json.
    Production,
    /// The manifest of your own last successful local build or run in loupe (spec D9).
    MyDev,
}

impl ChangeBaseKind {
    /// The word stored in `projects.change_base`, the same as over IPC.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uncommitted => "uncommitted",
            Self::Branch => "branch",
            Self::Production => "production",
            Self::MyDev => "myDev",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "uncommitted" => Some(Self::Uncommitted),
            "branch" => Some(Self::Branch),
            "production" => Some(Self::Production),
            "myDev" => Some(Self::MyDev),
            _ => None,
        }
    }
}

/// Which slice `build_changes` builds (changes spec D6).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BuildWhich {
    Outstanding,
    /// `build -s <roots>`
    Changed,
    /// `build -s <roots with +>`
    Impacted,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ChangesPhase {
    /// Nothing computed yet for this project in this session.
    #[default]
    Idle,
    /// Another run holds the project's dbt lock; see `waiting_for`.
    Waiting,
    Computing,
    Ready,
    Error,
}

/// Why computing the change set failed (ruling 17). Each kind has its own empty state.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ChangesErrorKind {
    /// The project is not inside a git repository: only Production and My dev are offered.
    NotGit,
    /// The repository has no commits yet.
    NoCommits,
    /// No merge base (shallow clone): "fetch with `git fetch --unshallow`".
    Shallow,
    /// Branch selected while on the default branch: "Use Uncommitted."
    OnDefaultBranch,
    /// Production selected, but there is no defer folder or it has no manifest.json.
    NoProdManifest,
    /// My dev selected before any successful local build or run: "Build something first".
    NoMyDevSnapshot,
    /// Installing the base's packages needed the network (changes spec D3).
    Offline,
    /// dbt failed (base parse or `ls`); the output is in `dbt_output`.
    Dbt,
}

/// The Changes page's state for one project, returned by `get_changes` at once and carried by
/// the `changes-updated` event whenever it changes (rulings 7 and 9).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangesState {
    pub state: ChangesPhase,
    /// The selected base (stored per project, default Branch).
    pub kind: ChangeBaseKind,
    /// The bases that can be computed here: no git repo leaves only Production and My dev, no
    /// defer folder removes Production. My dev is always offered (empty until a build).
    pub available_kinds: Vec<ChangeBaseKind>,
    /// While `waiting`: the active run's label, e.g. "build 37/212".
    pub waiting_for: Option<String>,
    /// While `error`: written for the user.
    pub error: Option<String>,
    pub error_kind: Option<ChangesErrorKind>,
    /// For `error_kind = dbt`: dbt's output, shown in a details element.
    pub dbt_output: Option<String>,
    /// The manifest was reloaded after `set` was computed: the page calls `get_changes` again.
    pub stale: bool,
    /// The last computed set. Kept (and shown dimmed) while waiting, computing or stale.
    pub set: Option<ChangeSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildCheck {
    pub causes: Vec<String>,
    pub unique_id: String,
    pub state: String,
    pub run_id: Option<RunId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BuildEstimate {
    pub parallel: f64,
    pub serial: f64,
    pub timed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BuildPlan {
    #[serde(skip)]
    pub target: Option<String>,
    pub checks: Vec<BuildCheck>,
    pub changed: BuildEstimate,
    pub impacted: BuildEstimate,
    pub outstanding: BuildEstimate,
    pub command: Option<String>,
    #[serde(skip)]
    pub selectors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub plan: BuildPlan,
    pub base: ChangeBase,
    /// Changed nodes: added, modified and renamed first, then deleted and disabled.
    pub roots: Vec<ChangeNode>,
    /// Everything downstream of the roots (roots excluded), tests counted on their nodes.
    pub impact: Vec<ImpactNode>,
    /// Unique ids of the exposures reached.
    pub exposures: Vec<String>,
    /// Changed files from git; empty for Production.
    pub files: Vec<ChangedFile>,
    /// Changed files that map to no node ("n changed files dbt doesn't count").
    pub unmapped_files: Vec<ChangedFile>,
    /// RFC 3339.
    pub computed_at: String,
    /// RFC 3339: generated_at of the current manifest the set was computed from.
    pub manifest_at: Option<String>,
    pub command: ChangeCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeBase {
    pub kind: ChangeBaseKind,
    /// The muted line under the base control, e.g.
    /// "vs merge base of feature/x and origin/main at a1b2c3d".
    pub label: String,
    /// The base commit (git bases).
    pub sha: Option<String>,
    /// e.g. "origin/main" (Branch).
    pub default_branch: Option<String>,
    /// Commits on HEAD since the merge base (Branch).
    pub commits_ahead: Option<u32>,
    /// Uncommitted files in the project (git bases).
    pub uncommitted_files: Option<u32>,
    /// The production manifest.json (Production).
    pub manifest_path: Option<String>,
    /// Age of the production manifest in seconds (Production); the page warns above 24 h.
    pub manifest_age: Option<u64>,
    /// Production only: changes merged since you branched also show (changes spec D2).
    pub includes_merged_note: bool,
    /// My dev: when the snapshot was last updated (RFC 3339).
    pub snapshot_at: Option<String>,
    /// My dev: the run that last updated the snapshot (it merges the nodes each build built).
    pub snapshot_run_id: Option<RunId>,
    /// My dev: that run's command while it is still stored (the page links it); None when the
    /// run is gone.
    pub snapshot_run_command: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnChange {
    pub name: String,
    pub kind: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeNode {
    #[serde(default)]
    pub yaml_paths: Vec<String>,
    #[serde(default)]
    pub column_changes: Vec<ColumnChange>,
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub change: ChangeKind,
    /// original_file_path.
    pub path: Option<String>,
    /// Renamed: the old file path.
    pub renamed_from: Option<String>,
    /// Newest local status.
    pub latest_status: Option<Status>,
    /// The node's attached tests in their latest local results (none for deleted and disabled
    /// nodes).
    pub tests: TestCounts,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ImpactFlag {
    /// Latest local status is error or fail, or an attached test's is.
    Failing,
    /// Materialized incremental: "may need `--full-refresh`".
    Incremental,
    /// No tests attached.
    Untested,
    /// An exposure.
    Exposure,
    /// No successful local build yet (ephemeral models excluded).
    NotBuilt,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImpactNode {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    pub materialization: Option<String>,
    /// Shortest distance from any root, 1 = direct child.
    pub depth: u32,
    /// Names of the roots it is reached from at that depth.
    pub via: Vec<String>,
    /// The node's attached tests in their latest local results.
    pub tests: TestCounts,
    pub latest_status: Option<Status>,
    pub flags: Vec<ImpactFlag>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum FileStatus {
    #[serde(rename = "A")]
    Added,
    #[serde(rename = "M")]
    Modified,
    #[serde(rename = "D")]
    Deleted,
    #[serde(rename = "R")]
    Renamed,
    /// Untracked.
    #[serde(rename = "?")]
    Untracked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub status: FileStatus,
    /// Relative to the project folder.
    pub path: String,
    /// Renamed: the old path.
    pub old_path: Option<String>,
}

/// One changed file's diff against the change set's git base (`get_file_diff`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub file: ChangedFile,
    /// Short sha of the base commit.
    pub base: String,
    /// Unified diff text (headers and hunks); empty when the content is the same.
    pub text: String,
    /// git reports a binary file; `text` has no hunks.
    pub binary: bool,
    /// Cut at the size cap.
    pub truncated: bool,
}

/// The exact commands the Build buttons start, as the command bar shows them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeCommand {
    /// e.g. "build -s a b", without defer flags.
    pub changed: String,
    /// e.g. "build -s a+ b+", without defer flags.
    pub impacted: String,
    /// What a build with "with defer" on adds, e.g. `--defer --favor-state --state /prod`. None
    /// when no production manifest is configured, so builds can't defer.
    pub defer: Option<String>,
    /// Whether "with defer" starts on (ruling 23): the project's defer toggle is on and a
    /// production manifest is set.
    pub defer_default: bool,
    /// The impacted set as a dbt selector against this base: `state:modified+ --state <folder>`.
    pub state_selector: String,
}

// ---- Compare with prod (compare spec D1 to D8) ----

/// Where a compare's key came from (D4).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum KeySource {
    /// A `primary_key` constraint, model-level or on a column.
    PrimaryKey,
    /// `unique_key` in the config.
    UniqueKey,
    /// A column with both a `unique` and a `not_null` test.
    Tests,
    /// A snapshot: dbt's own row id, `dbt_scd_id`.
    SnapshotId,
}

/// A column as the warehouse reports it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffColumnType {
    pub name: String,
    pub data_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffRetyped {
    pub name: String,
    pub dev_type: String,
    pub prod_type: String,
}

/// One shared column. With a key, `mismatches` counts matched keys whose values differ (None for
/// a retyped column, which is not compared value by value). Without a key, nulls and distinct
/// values per side.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffColumn {
    /// The dev name.
    pub name: String,
    /// The prod name: equal to `name`, or equal up to case.
    #[serde(default)]
    pub prod_name: String,
    /// With a key: matched keys whose values differ, counted in the sample when sampled.
    pub mismatches: Option<u64>,
    pub dev_nulls: Option<u64>,
    pub prod_nulls: Option<u64>,
    pub dev_distinct: Option<u64>,
    pub prod_distinct: Option<u64>,
}

/// What one compare found (D6). Stored as `data_diffs.payload_json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    /// "snowflake" or "duckdb".
    pub dialect: String,
    pub dev_relation: String,
    pub prod_relation: Option<String>,
    /// False: not in prod yet (no prod manifest entry, or no such table). Only `dev_rows` is set.
    pub in_prod: bool,
    pub dev_rows: u64,
    pub prod_rows: Option<u64>,
    /// The key columns as the dev warehouse names them; empty when rows were not matched by key.
    pub key: Vec<String>,
    /// The same key columns as prod names them.
    #[serde(default)]
    pub key_prod: Vec<String>,
    pub key_source: Option<KeySource>,
    /// Why an inferred key was not used: a key column missing on one side, or duplicate keys.
    pub key_note: Option<String>,
    /// 10 when both sides were sampled to the same 10% of keys; None when every row was read.
    /// Sampled, `added`, `removed`, `changed`, `matched`, the mismatches and the duplicate
    /// counts are counts in the sample (ruling 27); the row and NULL-key counts are full.
    pub sample_pct: Option<u32>,
    /// Rows with a NULL in a key column, left out of the matching (ruling 27).
    #[serde(default)]
    pub dev_null_keys: Option<u64>,
    #[serde(default)]
    pub prod_null_keys: Option<u64>,
    /// Keys occurring more than once; when any, the keyed counts are withheld (ruling 27).
    #[serde(default)]
    pub dev_duplicate_keys: Option<u64>,
    #[serde(default)]
    pub prod_duplicate_keys: Option<u64>,
    /// Columns the user chose to ignore that this compare left out (dev names).
    #[serde(default)]
    pub ignored: Vec<String>,
    /// Distinct counts are approximate (no key, large table).
    pub approx_distinct: bool,
    pub columns_added: Vec<DiffColumnType>,
    pub columns_removed: Vec<DiffColumnType>,
    pub columns_retyped: Vec<DiffRetyped>,
    /// With a key: keys only in dev, only in prod, in both with a differing value, in both.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub changed: Option<u64>,
    pub matched: Option<u64>,
    /// Shared columns in dev order; with a key, the key columns are left out.
    pub columns: Vec<DiffColumn>,
    /// When the dev build the compare read finished (RFC 3339).
    pub dev_built_at: Option<String>,
}

/// A stored compare (D7): the latest per node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredDiff {
    /// RFC 3339.
    pub ran_at: String,
    /// The local run whose build the dev side came from.
    pub dev_run_id: Option<RunId>,
    /// generated_at of the prod manifest the compare used.
    pub prod_generated_at: Option<String>,
    /// Why the result is stale ("rebuilt since", "edited since"); None while it is current.
    pub stale: Option<String>,
    /// When stale because of a newer build: when that build finished.
    #[serde(default)]
    pub rebuilt_at: Option<String>,
    pub result: DiffResult,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DiffPhase {
    #[default]
    Idle,
    /// Waiting for the project's previous compare to finish.
    Queued,
    Running,
}

/// One changed model on the Changes page, as Compare sees it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffNode {
    pub unique_id: String,
    /// Why Compare can't run (D3), shown in place of the button; None when it can.
    pub blocked: Option<String>,
    /// The longer explanation behind `blocked`.
    pub blocked_detail: Option<String>,
    /// The key a compare would use, as the manifest names it; empty when none was found.
    pub key: Vec<String>,
    pub key_source: Option<KeySource>,
    /// Columns the user ignores for this model; the next compare leaves them out.
    pub ignored: Vec<String>,
    pub phase: DiffPhase,
    /// The last compare failed (dbt's error); nothing was stored.
    pub error: Option<String>,
    /// The last compare was cancelled.
    pub cancelled: bool,
    pub result: Option<StoredDiff>,
}

/// `diff_results`: Compare's state for the current change set's models.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffResults {
    /// A production manifest is configured (defer folder with a manifest.json). Without one
    /// Compare is not offered.
    pub prod_configured: bool,
    /// generated_at of that manifest.
    pub prod_manifest_at: Option<String>,
    pub nodes: Vec<DiffNode>,
}

// ---- Health (plan Task 2, changes spec §3) ----

/// What `run_health_check` runs. `catalog` refreshes catalog.json and then recomputes drift.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum HealthCheckKind {
    Connection,
    Freshness,
    Drift,
    Catalog,
}

impl HealthCheckKind {
    /// The word stored in `health_checks.kind`, the same as over IPC.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Freshness => "freshness",
            Self::Drift => "drift",
            Self::Catalog => "catalog",
        }
    }
}

/// A result's status (ruling 16). `none` renders with the skipped glyph plus text.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HealthStatus {
    Success,
    Warn,
    Error,
    None,
}

impl HealthStatus {
    /// The word stored in `health_checks.status`, the same as over IPC.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HealthState {
    pub connection: Option<HealthResult<ConnectionPayload>>,
    pub freshness: Option<HealthResult<FreshnessPayload>>,
    pub drift: Option<HealthResult<DriftPayload>>,
    /// Sources with a freshness config (warn_after, error_after or loaded_at_field).
    pub freshness_configured: u32,
    pub source_count: u32,
    /// The 10 sources with the most downstream models, for the empty freshness state.
    pub top_sources: Vec<TopSource>,
    /// A check that is running now (ruling 10).
    pub running: Option<HealthRunning>,
}

/// The stored result of one check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HealthResult<P> {
    pub kind: HealthCheckKind,
    /// RFC 3339.
    pub ran_at: String,
    pub status: HealthStatus,
    /// One line for the status list, e.g. "ok, snowflake dev".
    pub summary: String,
    pub payload: P,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HealthRunning {
    pub kind: HealthCheckKind,
    pub run_id: RunId,
    /// RFC 3339; None while queued behind another run.
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopSource {
    pub unique_id: String,
    pub name: String,
    /// Downstream model count.
    pub downstream: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionPayload {
    pub target: Option<String>,
    pub adapter: Option<String>,
    /// dbt's message.
    pub message: String,
    /// On failure: the last 50 log lines.
    pub log_tail: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessPayload {
    /// Sorted by age / error limit, descending.
    pub rows: Vec<FreshnessRow>,
    /// Sources without a freshness config, counted in one line.
    pub unconfigured: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessRow {
    pub unique_id: String,
    /// "source_name.table_name"
    pub name: String,
    /// dbt's word: pass | warn | error | runtime error
    pub status: String,
    /// RFC 3339.
    pub max_loaded_at: Option<String>,
    pub age_secs: Option<f64>,
    /// The warn limit in seconds.
    pub warn_after: Option<f64>,
    /// The error limit in seconds.
    pub error_after: Option<f64>,
    /// Why a source could not be checked (runtime error), from dbt's error.
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DriftPayload {
    /// RFC 3339: catalog.json metadata.generated_at.
    pub catalog_at: Option<String>,
    /// A reported node had a successful local build after the catalog was generated (D7).
    pub stale: bool,
    pub rows: Vec<DriftRow>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DriftKind {
    /// Documented in YAML, not in the warehouse. Shown first.
    MissingInWarehouse,
    /// YAML declares a data_type that differs after normalising.
    TypeDiffers,
    /// No catalog entry (ephemeral excluded).
    NotBuilt,
    /// In the warehouse, not documented. Filter off by default.
    Undocumented,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DriftRow {
    pub unique_id: String,
    pub name: String,
    /// original_file_path, for the folder filter.
    pub path: Option<String>,
    pub kind: DriftKind,
    pub column: Option<String>,
    pub yaml_type: Option<String>,
    pub warehouse_type: Option<String>,
}

// ---- artifact locations (plan Task 2, locations spec) ----

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactLocation {
    /// 1 to 24 characters from [a-z0-9-]; the runs' `source`.
    pub name: String,
    pub path: String,
    /// False: the popover shows "not found, skipped".
    pub exists: bool,
    /// RFC 3339.
    pub last_scan_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_scan: Option<ScanReport>,
}

/// One scan's result, per location (stored) or summed over all of them (`sync_locations`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub imported: u32,
    /// Unreadable or unexpected parquet files.
    pub skipped_files: u32,
    pub first_error: Option<String>,
}

// ---- run logs, query cost, insights, freshness history, diagnostics (Wave 6) ----

/// One parsed log line of a run (ruling 13). Debug events are not kept.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// RFC 3339; None for lines dbt didn't stamp (stderr, loupe's own).
    pub ts: Option<String>,
    /// info | warn | error. A test or model result that warned or failed counts as warn or
    /// error even when dbt logged it at info.
    pub level: String,
    /// dbt's event code, e.g. "Q007" or "1097".
    pub code: Option<String>,
    /// dbt's event name, e.g. "LogTestResult".
    pub event: Option<String>,
    /// The node the event is about.
    pub unique_id: Option<String>,
    pub message: String,
}

/// The run Compare starts on (ruling 25), with the overlap that chose it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompareDefault {
    pub run_id: RunId,
    pub source: String,
    /// nodes both runs have
    pub shared: u32,
    /// nodes this run has
    pub total: u32,
}

/// What a node's query cost, when the adapter or the query log says (ruling 15).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeCost {
    pub query_id: Option<String>,
    pub rows_affected: Option<i64>,
    pub bytes: Option<i64>,
}

/// Per-node trends over stored results of one source (ruling 12).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Insights {
    /// The source these are about: "local" or a location's name.
    pub source: String,
    /// Sources with stored results, "local" first.
    pub sources: Vec<String>,
    /// RFC 3339: the start of the current 14-day window.
    pub since: String,
    pub nodes: Vec<NodeInsight>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeInsight {
    pub unique_id: String,
    pub name: String,
    pub resource_type: String,
    /// Results in the last 14 days.
    pub runs: u32,
    /// Median execution time over the last 14 days.
    pub median_secs: Option<f64>,
    /// Median over the 14 days before that.
    pub prev_median_secs: Option<f64>,
    /// median / prev_median - 1, when both exist.
    pub change: Option<f64>,
    /// Errored or failed results over all results in the last 14 days, 0 to 1.
    pub fail_rate: f64,
    /// Status flips between pass and fail over the last 20 results.
    pub flips: u32,
    /// Summed execution time over the last 14 days: what the node costs the warehouse.
    pub total_secs: f64,
    pub last_status: Status,
    /// RFC 3339.
    pub last_at: Option<String>,
    /// The latest run with a result for this node.
    pub last_run_id: RunId,
    /// From the latest result that has them.
    pub cost: NodeCost,
}

/// Freshness checks over time per source table, local and imported (ruling 14).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessHistory {
    /// Sources with stored checks, "local" first.
    pub sources: Vec<String>,
    /// The one to show first: an imported source when there is one, else "local".
    pub default_source: Option<String>,
    pub tables: Vec<FreshnessSeries>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessSeries {
    pub source: String,
    pub unique_id: String,
    pub name: String,
    pub warn_after: Option<f64>,
    pub error_after: Option<f64>,
    /// Oldest first, at most 30.
    pub points: Vec<FreshnessPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessPoint {
    /// RFC 3339: when the check ran.
    pub checked_at: String,
    pub status: String,
    pub max_loaded_at: Option<String>,
    pub age_secs: Option<f64>,
}

/// Log warnings and errors of the last 14 days, grouped by event code.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    /// RFC 3339.
    pub since: String,
    /// Errors first, then by count.
    pub groups: Vec<DiagnosticGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticGroup {
    /// dbt's event code; "" when the lines had none.
    pub code: String,
    pub event: Option<String>,
    /// The worst level in the group: warn or error.
    pub level: String,
    pub count: u32,
    /// The newest line's message.
    pub sample: String,
    /// Affected nodes, by name; at most 12.
    pub nodes: Vec<FailureRef>,
    pub node_count: u32,
    /// "local" and location names it came from.
    pub sources: Vec<String>,
    /// The newest run with such a line.
    pub last_run_id: RunId,
    pub last_at: Option<String>,
}

// ---- macros ----

/// Whose macro it is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MacroOrigin {
    /// The project's own.
    Project,
    /// An installed package (packages.yml).
    Package,
    /// dbt's built-in `dbt` package and the adapter's `dbt_<adapter>`.
    Dbt,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacroRef {
    pub unique_id: String,
    pub name: String,
    pub package_name: String,
    pub origin: MacroOrigin,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacroArg {
    pub name: String,
    pub data_type: Option<String>,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacroDetail {
    pub unique_id: String,
    pub name: String,
    pub package_name: String,
    pub origin: MacroOrigin,
    /// The file, relative to its package.
    pub path: Option<String>,
    pub description: String,
    pub arguments: Vec<MacroArg>,
    /// The macro's source as dbt read it.
    pub sql: String,
    /// Macros it calls.
    pub calls: Vec<MacroRef>,
    /// Macros that call it.
    pub called_by: Vec<MacroRef>,
    /// Models, tests and other nodes whose code calls it directly.
    pub used_by: Vec<NodeRef>,
    /// The file is on disk in the project or its installed packages.
    pub can_open: bool,
}

// ---- environment variables and overrides ----

/// Where a variable's value comes from, highest first.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EnvSource {
    /// Set in loupe for this project.
    Override,
    /// The project's `.env`.
    Dotenv,
    /// loupe's own process environment.
    Process,
    /// The literal default in `env_var('NAME', 'default')`.
    Default,
    Unset,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    pub name: String,
    /// The name looks like a password, key or token: values only through `reveal_env_var`.
    pub secret: bool,
    pub source: EnvSource,
    /// The value dbt gets; None when secret or unset.
    pub value: Option<String>,
    /// Without the override: where the value would come from, and the value (None when secret).
    pub base_source: EnvSource,
    pub base_value: Option<String>,
    /// The literal default of the first `env_var()` call that has one.
    pub default: Option<String>,
    /// A default dbt evaluates, as written, e.g. `target.database`: what an unset variable falls
    /// back to.
    pub fallback: Option<String>,
    /// Project files that read it, relative, at most a few.
    pub files: Vec<String>,
    /// `env_var()` calls reading it; 0 for an override the project no longer reads.
    pub uses: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnvState {
    /// Overridden first, then by name.
    pub vars: Vec<EnvVar>,
    /// The `.env` loupe reads, when there is one.
    pub dotenv_path: Option<String>,
    pub overrides: u32,
}

// ---- events ----

/// Event "run-update"
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunUpdate {
    pub project_id: ProjectId,
    pub run_id: RunId,
    pub seq: u64,
    /// Changed node statuses since the last update
    pub nodes: BTreeMap<String, Status>,
    pub log: Vec<String>,
    pub summary: RunSummary,
    pub finished: bool,
}

/// Event "index-updated"
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndexUpdated {
    pub project_id: ProjectId,
    pub parse_error: Option<String>,
}

/// Event "changes-updated": a project's ChangesState changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangesUpdated {
    pub project_id: ProjectId,
    pub state: ChangesState,
}

pub const EVENT_RUN_UPDATE: &str = "run-update";
pub const EVENT_INDEX_UPDATED: &str = "index-updated";
pub const EVENT_CHANGES_UPDATED: &str = "changes-updated";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    /// The wire words api.ts relies on.
    #[test]
    fn contract_words() {
        assert_eq!(
            to_value(ChangesState::default()).unwrap(),
            json!({
                "state": "idle", "kind": "branch", "availableKinds": [], "waitingFor": null,
                "error": null, "errorKind": null, "dbtOutput": null, "stale": false, "set": null
            })
        );
        assert_eq!(
            to_value(ChangesErrorKind::OnDefaultBranch).unwrap(),
            "onDefaultBranch"
        );
        assert_eq!(
            to_value(ChangesErrorKind::NoMyDevSnapshot).unwrap(),
            "noMyDevSnapshot"
        );
        assert_eq!(to_value(ImpactFlag::NotBuilt).unwrap(), "notBuilt");
        assert_eq!(to_value(FileStatus::Untracked).unwrap(), "?");
        assert_eq!(to_value(FileStatus::Renamed).unwrap(), "R");
        assert_eq!(
            to_value(DriftKind::MissingInWarehouse).unwrap(),
            "missingInWarehouse"
        );
        assert_eq!(to_value(HealthStatus::None).unwrap(), "none");
        for k in [
            HealthCheckKind::Connection,
            HealthCheckKind::Freshness,
            HealthCheckKind::Drift,
            HealthCheckKind::Catalog,
        ] {
            assert_eq!(to_value(k).unwrap(), k.as_str());
        }
        for k in [
            ChangeBaseKind::Uncommitted,
            ChangeBaseKind::Branch,
            ChangeBaseKind::Production,
            ChangeBaseKind::MyDev,
        ] {
            assert_eq!(to_value(k).unwrap(), k.as_str());
            assert_eq!(ChangeBaseKind::parse(k.as_str()), Some(k));
        }
        let w: BuildWhich = serde_json::from_value(json!("impacted")).unwrap();
        assert_eq!(w, BuildWhich::Impacted);
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildStatus {
    pub state: &'static str,
    pub run_id: Option<RunId>,
    pub at: Option<String>,
    pub failed: bool,
    pub before: Option<String>,
    pub after: Option<String>,
    pub columns: Vec<ColumnChange>,
}

#[derive(Debug, Serialize)]
pub struct DefinitionDiff {
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YamlRule {
    pub kind: String,
    pub columns: Vec<String>,
    pub detail: Option<String>,
    pub target: Option<String>,
    pub target_id: Option<String>,
    pub fields: Vec<String>,
    pub test_id: Option<String>,
}
