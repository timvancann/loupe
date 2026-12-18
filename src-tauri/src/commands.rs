//! Every Tauri command the UI calls. Argument names are snake_case here and camelCase in JS
//! (Tauri converts). Errors are strings written for the user.
//!
//! Signatures are the contract (see types.rs and src/lib/api.ts); change them only together
//! with api.ts. Each body delegates to `core::Core`.

use crate::state::AppState;
use crate::types::*;
use tauri::State;

type R<T> = Result<T, String>;

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> R<Vec<Project>> {
    state.core.list_projects().await
}

/// Scans `path` for dbt projects and adds the new ones. Returns the projects added.
#[tauri::command]
pub async fn add_folder(state: State<'_, AppState>, path: String) -> R<Vec<Project>> {
    state.core.add_folder(path).await
}

#[tauri::command]
pub async fn remove_project(state: State<'_, AppState>, project_id: ProjectId) -> R<()> {
    state.core.remove_project(project_id).await
}

#[tauri::command]
pub async fn get_project(state: State<'_, AppState>, project_id: ProjectId) -> R<ProjectDetail> {
    state.core.get_project(project_id).await
}

#[tauri::command]
pub async fn project_home(state: State<'_, AppState>, project_id: ProjectId) -> R<ProjectHome> {
    state.core.project_home(project_id).await
}

#[tauri::command]
pub async fn set_target(
    state: State<'_, AppState>,
    project_id: ProjectId,
    target: Option<String>,
) -> R<()> {
    state.core.set_target(project_id, target).await
}

#[tauri::command]
pub async fn set_defer(
    state: State<'_, AppState>,
    project_id: ProjectId,
    state_path: Option<String>,
    enabled: bool,
) -> R<()> {
    state.core.set_defer(project_id, state_path, enabled).await
}

/// Every model, source, seed, snapshot, exposure and analysis, for the sidebar tree.
#[tauri::command]
pub async fn resource_tree(state: State<'_, AppState>, project_id: ProjectId) -> R<Vec<TreeItem>> {
    state.core.resource_tree(project_id).await
}

/// Max 50 hits.
#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    project_id: ProjectId,
    query: String,
) -> R<Vec<SearchHit>> {
    state.core.search(project_id, query).await
}

#[tauri::command]
pub async fn get_node(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<NodeDetail> {
    state.core.get_node(project_id, unique_id).await
}

#[tauri::command]
pub async fn get_lineage(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
    up: u32,
    down: u32,
) -> R<Lineage> {
    state
        .core
        .get_lineage(project_id, unique_id, up, down)
        .await
}

/// The selector Lineage page: the nodes `dbt ls --select <select>` gives, and their edges.
#[tauri::command]
pub async fn select_lineage(
    state: State<'_, AppState>,
    project_id: ProjectId,
    select: String,
) -> R<Lineage> {
    state.core.select_lineage(project_id, select).await
}

#[tauri::command]
pub async fn column_lineage(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
    column: String,
) -> R<ColumnLineage> {
    state
        .core
        .column_lineage(project_id, unique_id, column)
        .await
}

/// Runs `dbt compile --generate-info-schema --static-analysis strict` as a run.
#[tauri::command]
pub async fn refresh_lineage(state: State<'_, AppState>, project_id: ProjectId) -> R<RunId> {
    state.core.refresh_lineage(project_id).await
}

/// `command` as typed, with or without a leading "dbt". Queues when the project is busy.
#[tauri::command]
pub async fn run_command(
    state: State<'_, AppState>,
    project_id: ProjectId,
    command: String,
) -> R<RunId> {
    state.core.run_command(project_id, command).await
}

#[tauri::command]
pub async fn cancel_run(state: State<'_, AppState>, run_id: RunId) -> R<()> {
    state.core.cancel_run(run_id).await
}

/// The running (or queued) run's current state, for pages opened mid-run.
#[tauri::command]
pub async fn active_run(state: State<'_, AppState>, project_id: ProjectId) -> R<Option<LiveRun>> {
    state.core.active_run(project_id).await
}

/// Newest first, max 200.
#[tauri::command]
pub async fn list_runs(state: State<'_, AppState>, project_id: ProjectId) -> R<Vec<RunSummary>> {
    state.core.list_runs(project_id).await
}

#[tauri::command]
pub async fn investigation(
    state: State<'_, AppState>,
    project_id: ProjectId,
    run_id: RunId,
) -> R<Investigation> {
    state.core.investigation(project_id, run_id).await
}

#[tauri::command]
pub async fn agent_clients(state: State<'_, AppState>) -> R<Vec<CodingAgent>> {
    state.core.agent_clients().await
}

#[tauri::command]
pub async fn query_context(
    state: State<'_, AppState>,
    project_id: ProjectId,
    question: String,
    descriptions: bool,
) -> R<QueryContext> {
    state
        .core
        .query_context(project_id, question, descriptions)
        .await
}

#[tauri::command]
pub async fn draft_query(
    state: State<'_, AppState>,
    project_id: ProjectId,
    options: QueryRequest,
) -> R<QueryDraft> {
    state.core.draft_query(project_id, options).await
}

#[tauri::command]
pub async fn summarize_run(
    state: State<'_, AppState>,
    project_id: ProjectId,
    run_id: RunId,
    agent: CodingAgent,
    request: String,
) -> R<AgentReport> {
    state
        .core
        .summarize_run(project_id, run_id, agent, request)
        .await
}

#[tauri::command]
pub fn cancel_summary(state: State<'_, AppState>, request: String) {
    state.core.cancel_summary(&request);
}

#[tauri::command]
pub async fn handoff_run(
    state: State<'_, AppState>,
    project_id: ProjectId,
    run_id: RunId,
    agent: CodingAgent,
) -> R<()> {
    state.core.handoff_run(project_id, run_id, agent).await
}

#[tauri::command]
pub async fn get_run(state: State<'_, AppState>, run_id: RunId) -> R<RunDetail> {
    state.core.get_run(run_id).await
}

/// A running run's node results, for the run page's live poll; None once it is not live.
#[tauri::command]
pub async fn live_results(state: State<'_, AppState>, run_id: RunId) -> R<Option<Vec<NodeResult>>> {
    Ok(state.core.live_results(run_id))
}

/// The run the run page compares with first (ruling 25), with the overlap that chose it.
#[tauri::command]
pub async fn compare_default(
    state: State<'_, AppState>,
    run_id: RunId,
) -> R<Option<CompareDefault>> {
    state.core.compare_default(run_id).await
}

/// Per-node trends of one source; None picks prod when there is one (ruling 12).
#[tauri::command]
pub async fn get_insights(
    state: State<'_, AppState>,
    project_id: ProjectId,
    source: Option<String>,
) -> R<Insights> {
    state.core.get_insights(project_id, source).await
}

/// Freshness checks over time per source and table, local and imported.
#[tauri::command]
pub async fn get_freshness_history(
    state: State<'_, AppState>,
    project_id: ProjectId,
) -> R<FreshnessHistory> {
    state.core.get_freshness_history(project_id).await
}

/// Log warnings and errors of the last 14 days, grouped by event code.
#[tauri::command]
pub async fn get_diagnostics(state: State<'_, AppState>, project_id: ProjectId) -> R<Diagnostics> {
    state.core.get_diagnostics(project_id).await
}

/// This node's results across runs, newest first across all saved sources.
#[tauri::command]
pub async fn node_history(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<Vec<NodeHistoryEntry>> {
    state.core.node_history(project_id, unique_id).await
}

/// `dbt show --select <node> --limit <limit>`, outside the dbt lock (ruling 6); a new preview
/// cancels the previous one.
#[tauri::command]
pub async fn preview(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
    limit: u32,
) -> R<QueryResult> {
    state.core.preview(project_id, unique_id, limit).await
}

/// `dbt show --inline <sql> --limit <limit>`, outside the dbt lock; a new query cancels the
/// previous one. Fails with "Query cancelled." when cancelled.
#[tauri::command]
pub async fn run_sql(
    state: State<'_, AppState>,
    project_id: ProjectId,
    sql: String,
    limit: u32,
) -> R<QueryResult> {
    state.core.run_sql(project_id, sql, limit).await
}

/// `dbt compile --inline <sql>`: the compiled SQL.
#[tauri::command]
pub async fn compile_sql(
    state: State<'_, AppState>,
    project_id: ProjectId,
    sql: String,
) -> R<String> {
    state.core.compile_sql(project_id, sql).await
}

/// Keeps an edited query in the history without running it.
#[tauri::command]
pub async fn save_query(state: State<'_, AppState>, project_id: ProjectId, sql: String) -> R<()> {
    state.core.save_query(project_id, sql).await
}

/// Stops the editor's running show (or compile), if any.
#[tauri::command]
pub async fn cancel_show(
    state: State<'_, AppState>,
    project_id: ProjectId,
    editor: ShowEditor,
) -> R<()> {
    state.core.cancel_show(project_id, editor).await
}

/// Compare with prod for the current change set's models: guards, keys, stored results.
#[tauri::command]
pub async fn diff_results(state: State<'_, AppState>, project_id: ProjectId) -> R<DiffResults> {
    state.core.diff_results(project_id).await
}

/// Compares a model's dev and prod relations and stores the result. Fails with the guard's
/// reason, dbt's error, or "Query cancelled.".
#[tauri::command]
pub async fn compare_model(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<StoredDiff> {
    state.core.compare_model(project_id, unique_id).await
}

/// Stops a model's queued or running compare.
#[tauri::command]
pub async fn cancel_diff(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<()> {
    state.core.cancel_diff(project_id, unique_id).await
}

/// A SQL workbench query from a stored compare: `kind` "column" lists the keys where `column`
/// differs between dev and prod, "added" and "removed" the rows only in dev or only in prod.
#[tauri::command]
pub async fn diff_drill_sql(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
    kind: String,
    column: Option<String>,
) -> R<String> {
    state
        .core
        .diff_drill_sql(project_id, unique_id, kind, column)
        .await
}

/// Sets the columns a model's compares leave out; applies from the next compare.
#[tauri::command]
pub async fn set_diff_ignored(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
    columns: Vec<String>,
) -> R<()> {
    state
        .core
        .set_diff_ignored(project_id, unique_id, columns)
        .await
}

/// Newest first, max 100.
#[tauri::command]
pub async fn query_history(
    state: State<'_, AppState>,
    project_id: ProjectId,
) -> R<Vec<QueryHistoryEntry>> {
    state.core.query_history(project_id).await
}

/// Names for ref()/source() autocomplete.
#[tauri::command]
pub async fn list_refs(state: State<'_, AppState>, project_id: ProjectId) -> R<Vec<RefName>> {
    state.core.list_refs(project_id).await
}

/// `zed <file>:<line>`, falling back to the OS default app.
#[tauri::command]
pub async fn open_in_editor(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<()> {
    state.core.open_in_editor(project_id, unique_id).await
}

/// README.md, dbt_project.yml and profiles.yml (secrets masked) from the project root.
#[tauri::command]
pub async fn project_files(
    state: State<'_, AppState>,
    project_id: ProjectId,
) -> R<Vec<ProjectFile>> {
    state.core.project_files(project_id).await
}

/// Opens the project folder in Zed, falling back to the OS default app.
#[tauri::command]
pub async fn open_project_in_editor(state: State<'_, AppState>, project_id: ProjectId) -> R<()> {
    state.core.open_project_in_editor(project_id).await
}

/// Everything the command bar completes from: node names, tags, folders, selectors, macros, targets.
#[tauri::command]
pub async fn completions(state: State<'_, AppState>, project_id: ProjectId) -> R<Completions> {
    state.core.completions(project_id).await
}

/// Runs dbt-score now and returns the new summary; null when the project doesn't declare it.
#[tauri::command]
pub async fn run_dbt_score(
    state: State<'_, AppState>,
    project_id: ProjectId,
) -> R<Option<ScoreSummary>> {
    state.core.run_dbt_score(project_id).await
}

// ---- Changes (plan Tasks 2 and 6) ----

/// The current ChangesState at once; computes in the background when `refresh` is set or the
/// cached set is stale. Progress arrives as "changes-updated" events.
#[tauri::command]
pub async fn get_changes(
    state: State<'_, AppState>,
    project_id: ProjectId,
    refresh: bool,
) -> R<ChangesState> {
    state.core.get_changes(project_id, refresh).await
}

/// Stores the base kind for the project and recomputes.
#[tauri::command]
pub async fn set_change_base(
    state: State<'_, AppState>,
    project_id: ProjectId,
    kind: ChangeBaseKind,
) -> R<()> {
    state.core.set_change_base(project_id, kind).await
}

/// The diff of one file of the current change set against its git base.
#[tauri::command]
pub async fn get_file_diff(
    state: State<'_, AppState>,
    project_id: ProjectId,
    path: String,
) -> R<FileDiff> {
    state.core.get_file_diff(project_id, path).await
}

/// Builds the changed or impacted slice of the ready change set as a normal run.
#[tauri::command]
pub async fn build_changes(
    state: State<'_, AppState>,
    project_id: ProjectId,
    which: BuildWhich,
    defer: Option<bool>,
) -> R<RunId> {
    state.core.build_changes(project_id, which, defer).await
}

// ---- macros ----

/// A macro's source, arguments, callers and callees, and the nodes that call it.
#[tauri::command]
pub async fn get_macro(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: String,
) -> R<MacroDetail> {
    state.core.get_macro(project_id, unique_id).await
}

// ---- environment variables ----

/// The variables the project reads and loupe's overrides; secret values masked.
#[tauri::command]
pub async fn get_env(state: State<'_, AppState>, project_id: ProjectId) -> R<EnvState> {
    state.core.get_env(project_id).await
}

/// Sets an override (`value`) or removes it (null); dbt re-parses with it.
#[tauri::command]
pub async fn set_env_override(
    state: State<'_, AppState>,
    project_id: ProjectId,
    name: String,
    value: Option<String>,
) -> R<EnvState> {
    state.core.set_env_override(project_id, name, value).await
}

/// One variable's value as dbt gets it, secret names included: the explicit reveal.
#[tauri::command]
pub async fn reveal_env_var(
    state: State<'_, AppState>,
    project_id: ProjectId,
    name: String,
) -> R<Option<String>> {
    state.core.reveal_env_var(project_id, name).await
}

// ---- Health (plan Tasks 2 and 7) ----

/// Starts a check as a run; drift computes from the artifacts at once and returns null.
#[tauri::command]
pub async fn run_health_check(
    state: State<'_, AppState>,
    project_id: ProjectId,
    kind: HealthCheckKind,
) -> R<Option<RunId>> {
    state.core.run_health_check(project_id, kind).await
}

#[tauri::command]
pub async fn get_health(state: State<'_, AppState>, project_id: ProjectId) -> R<HealthState> {
    state.core.get_health(project_id).await
}

// ---- artifact locations (plan Tasks 2 and 8) ----

#[tauri::command]
pub async fn list_locations(
    state: State<'_, AppState>,
    project_id: ProjectId,
) -> R<Vec<ArtifactLocation>> {
    state.core.list_locations(project_id).await
}

/// Returns the updated list.
#[tauri::command]
pub async fn add_location(
    state: State<'_, AppState>,
    project_id: ProjectId,
    name: String,
    path: String,
) -> R<Vec<ArtifactLocation>> {
    state.core.add_location(project_id, name, path).await
}

/// Returns the updated list. Runs already imported from it stay.
#[tauri::command]
pub async fn remove_location(
    state: State<'_, AppState>,
    project_id: ProjectId,
    name: String,
) -> R<Vec<ArtifactLocation>> {
    state.core.remove_location(project_id, name).await
}

/// Scans every location now and returns what was imported.
#[tauri::command]
pub async fn sync_locations(state: State<'_, AppState>, project_id: ProjectId) -> R<ScanReport> {
    state.core.sync_locations(project_id).await
}

/// Opens an http(s) or mailto link in the system browser, never inside the app window.
#[tauri::command]
pub async fn open_url(url: String) -> R<()> {
    crate::util::open_url(&url)
}

#[tauri::command]
pub async fn build_status(
    state: State<'_, AppState>,
    project_id: ProjectId,
    unique_id: Option<String>,
) -> R<std::collections::HashMap<String, BuildStatus>> {
    state.core.build_status(project_id, unique_id).await
}

#[tauri::command]
pub async fn build_diff(
    state: State<'_, AppState>,
    project_id: ProjectId,
    run_id: RunId,
    unique_id: String,
) -> R<Vec<DefinitionDiff>> {
    state.core.build_diff(project_id, run_id, unique_id).await
}
