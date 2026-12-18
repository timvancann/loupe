// The UI contract. Mirrors src-tauri/src/types.rs and src-tauri/src/commands.rs by hand:
// change both together. Outside Tauri (plain `npm run dev` in a browser) every call is served
// by ./mock.ts, so the UI can be built and reviewed without the backend.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type ProjectId = number;
export type RunId = number;
export type CodingAgent = 'codex' | 'claude';
export interface QueryContext {
	adapter: string;
	total: number;
	assets: string[];
}

export interface QueryRequest {
	question: string;
	agent: CodingAgent;
	model: string;
	descriptions: boolean;
	request: string;
	context: QueryContext;
}

export interface QueryDraft {
	title: string;
	sql: string;
	assumptions: string;
}

export interface AgentReport {
	summary: string;
	evidence: string;
	nextStep: string;
}
export interface Investigation {
	clients: CodingAgent[];
	project: string;
	prompt: string;
}
/** dbt's words: running, success, error, fail, warn, pass, skipped */
export type Status = string;

export interface DbtInfo {
	found: boolean;
	path: string;
	version: string | null;
	flavour: 'oss' | 'full' | 'unknown';
	problem: string | null;
}

export interface Project {
	id: ProjectId;
	name: string;
	path: string;
	dbt: DbtInfo;
	running: boolean;
	latestRun: RunSummary | null;
}

export interface ProjectDetail {
	project: Project;
	targets: string[];
	target: string | null;
	defaultTarget: string | null;
	adapter: string | null;
	deferPath: string | null;
	deferEnabled: boolean;
	manifestParsedAt: string | null;
	counts: Record<string, number>;
	indexError: string | null;
	parseError: string | null;
	/** `profile:` from dbt_project.yml */
	profile: string | null;
	/** null when the project doesn't declare dbt-score. */
	dbtScore: ScoreSummary | null;
}

/** dbt-score for the whole project; only present when the project declares it. */
export interface ScoreSummary {
	/** null until the first report. */
	score: number | null;
	pass: boolean | null;
	failProjectUnder: number | null;
	failAnyItemUnder: number | null;
	/** Under failAnyItemUnder or not passing. */
	failingItems: number;
	/** At least one rule not OK (failing ones included). */
	itemsWithFindings: number;
	items: number;
	computedAt: string | null;
	running: boolean;
	/** The latest run failed; the previous report, if any, stays. */
	error: string | null;
	/** Failing first, then lowest scores among items with findings; max 12. */
	findings: ScoreItem[];
}

export interface ScoreItem {
	uniqueId: string;
	name: string;
	resourceType: string;
	score: number;
	failing: boolean;
	/** Display names of the rules that aren't OK. */
	rules: string[];
}

export interface NodeScore {
	score: number;
	pass: boolean;
	failing: boolean;
	/** Not OK first (rule errors, then by severity), then the passing ones. */
	rules: ScoreRule[];
}

export interface ScoreRule {
	/** Full rule id */
	id: string;
	/** Last dotted segment of the id */
	name: string;
	/** OK, WARN, ERR, ... */
	result: string;
	severity: string | null;
	message: string | null;
	ok: boolean;
	/** The rule raised an exception (ERR). */
	errored: boolean;
}

/** README.md, dbt_project.yml or profiles.yml from the project root. */
export interface ProjectFile {
	name: string;
	content: string;
	/** Secret values replaced by a placeholder (profiles.yml). */
	masked: number;
	truncated: boolean;
}

export interface AttentionItem {
	uniqueId: string;
	name: string;
	resourceType: string;
	status: Status;
	completedAt: string | null;
	message: string | null;
	/** Tests: the failing row count. */
	failures: number | null;
	/** The run that produced this result. */
	runId: RunId | null;
}

export interface RecentEdit {
	path: string;
	uniqueId: string | null;
	savedAt: string;
	parseState: 'pending' | 'parsed' | 'error';
}

export interface ProjectHome {
	attention: AttentionItem[];
	recentEdits: RecentEdit[];
	recentRuns: RunSummary[];
	/** null when the project doesn't declare dbt-score. */
	dbtScore: ScoreSummary | null;
}

export interface TreeItem {
	uniqueId: string;
	name: string;
	resourceType: string;
	folder: string;
	packageName: string;
	status: Status | null;
}

/** project: the project's own; package: installed from packages.yml; dbt: dbt's built-ins
 * (the dbt package and the adapter's). */
export type MacroOrigin = 'project' | 'package' | 'dbt';

export interface MacroRef {
	uniqueId: string;
	name: string;
	packageName: string;
	origin: MacroOrigin;
}

export interface MacroDetail extends MacroRef {
	/** relative to its package */
	path: string | null;
	description: string;
	arguments: { name: string; dataType: string | null; description: string }[];
	sql: string;
	calls: MacroRef[];
	calledBy: MacroRef[];
	/** nodes whose code calls it directly */
	usedBy: NodeRef[];
	canOpen: boolean;
}

export interface SearchHit {
	uniqueId: string;
	name: string;
	resourceType: string;
	/** file path; a run's command for runs */
	path: string | null;
	/** runs match by 'id' (#12) or 'command' */
	matched: 'name' | 'column' | 'description' | 'id' | 'command';
	/** a test's column */
	column: string | null;
	/** matched text; a run's status for runs */
	snippet: string | null;
	/** tests: the node they are attached to, where their result shows */
	parent: string | null;
	/** resourceType 'run': the run's id */
	runId: number | null;
	/** runs: when it started */
	startedAt: string | null;
}

export interface ColumnInfo {
	name: string;
	dataType: string | null;
	description: string;
	tests: string[];
	meta: Meta;
	/** Declared constraints, column and model level: "not_null", "check: amount >= 0". */
	constraints: string[];
}

export interface TestInfo {
	uniqueId: string;
	name: string;
	kind: 'data' | 'unit';
	column: string | null;
	status: Status | null;
	meta: Meta;
	/** From the latest local result. */
	message: string | null;
	/** Failing rows in the latest local result. */
	failures: number | null;
	/** The run of the latest local result. */
	lastRunId: RunId | null;
	/** The compiled test SQL from the current compile in the target folder. */
	compiledSql: string | null;
	/** Why compiledSql is missing, for the user (data tests only). */
	compiledSqlMissing: string | null;
	/** The node whose column `column` names; null when that is ambiguous. */
	attachedNode: string | null;
	/** unique, not_null, accepted_values, relationships: a query for the flagged rows themselves. */
	failingRowsSql: string | null;
	/** Generic data tests: the short name ("not_null", "unique"); null otherwise. */
	testName: string | null;
}

export interface NodeStatus {
	status: Status;
	executionTime: number | null;
	completedAt: string | null;
	runId: RunId | null;
	message: string | null;
	/** Tests: failing rows. */
	failures: number | null;
}

export interface NodeRef {
	uniqueId: string;
	name: string;
	resourceType: string;
	status: Status | null;
}

export interface YamlRule {
	kind: string;
	columns: string[];
	detail: string | null;
	target: string | null;
	targetId: string | null;
	fields: string[];
	testId: string | null;
}

export interface NodeDetail {
	rules: YamlRule[];
	uniqueId: string;
	name: string;
	resourceType: string;
	materialized: string | null;
	packageName: string;
	path: string | null;
	relation: string | null;
	description: string;
	tags: string[];
	rawCode: string | null;
	compiledCode: string | null;
	compiledAt: string | null;
	compiledStale: boolean;
	columns: ColumnInfo[];
	tests: TestInfo[];
	latest: NodeStatus | null;
	parents: NodeRef[];
	children: NodeRef[];
	/** Snapshots: config keys the user set, snapshot keys first. Empty otherwise. */
	config: ConfigEntry[];
	/** Exposures: what the YAML declares; depends_on is `parents`. */
	exposure: ExposureInfo | null;
	meta: Meta;
	/** null when dbt-score isn't declared or has no result for this node. */
	dbtScore: NodeScore | null;
	/** tests: the node the test is attached to, whose Tests section shows its result */
	testOf: string | null;
	/** Models: private | protected | public. */
	access: string | null;
	/** Models: whether the contract is enforced; null for resources without contracts. */
	contractEnforced: boolean | null;
	version: string | null;
	latestVersion: string | null;
	group: string | null;
	/** meta.owner, else the group's owner. */
	owner: string | null;
	/** Sources: freshness config and reach. */
	source: SourceInfo | null;
}

export interface SourceInfo {
	loadedAtField: string | null;
	/** seconds */
	warnAfter: number | null;
	/** seconds */
	errorAfter: number | null;
	/** Distinct models downstream, at any depth. */
	downstreamModels: number;
}

/** A node's attached tests in their latest local results. */
export interface TestCounts {
	total: number;
	/** latest result fail or error */
	failing: number;
	/** has a latest result */
	run: number;
}

export interface ConfigEntry {
	key: string;
	value: unknown;
}

export interface ExposureInfo {
	label: string | null;
	exposureType: string | null;
	maturity: string | null;
	ownerName: string | null;
	ownerEmail: string | null;
	url: string | null;
}

/** A `meta` object as declared in YAML (merged with `config.meta`); empty when none. */
export type Meta = Record<string, unknown>;

export interface GraphNode {
	uniqueId: string;
	name: string;
	resourceType: string;
	materialized: string | null;
	status: Status | null;
	layer: 'staging' | 'intermediate' | 'marts' | 'other';
	hasHiddenParents: boolean;
	hasHiddenChildren: boolean;
	columns: string[];
	/** dbt-score: true failing, false passing, null not scored. */
	scoreFailing: boolean | null;
	/** The node's own tests (the tests lens). */
	tests: TestCounts;
}

export interface Lineage {
	nodes: GraphNode[];
	/** [parent, child] */
	edges: [string, string][];
}

export interface ColumnEdge {
	parentNode: string;
	parentColumn: string;
	childNode: string;
	childColumn: string;
	evolution: string;
}

export interface ColumnConsumer {
	node: string;
	column: string;
	tests: string[];
	/** Model-level dependencies only. */
	exposures: string[];
}

export interface ColumnLineage {
	/** Starting column followed by downstream columns in breadth-first order. */
	consumers: ColumnConsumer[];
	available: boolean;
	reason: string | null;
	edges: ColumnEdge[];
	/** No lineage and the latest Refresh lineage run failed: that run. */
	failedRun: RunId | null;
	/** The key dbt error line from that run. */
	error: string | null;
}

export interface RunSummary {
	changeBuild?: BuildWhich;
	id: RunId;
	projectId: ProjectId;
	command: string;
	target: string | null;
	deferred: boolean;
	status: 'queued' | 'running' | 'success' | 'error' | 'cancelled';
	startedAt: string | null;
	finishedAt: string | null;
	counts: Record<string, number>;
	total: number | null;
	/** 'local' for runs loupe started (or found in target/), else the artifact location's name. */
	source: string;
	/** Imported runs only. */
	gitSha: string | null;
	/** Imported runs only. */
	gitBranch: string | null;
	/** The first node that errored or failed, by completion time. */
	firstFailure: { uniqueId: string; name: string } | null;
}

export interface LiveRun {
	summary: RunSummary;
	nodes: Record<string, Status>;
	logTail: string[];
	seq: number;
}

export interface NodeResult {
	uniqueId: string;
	name: string;
	resourceType: string;
	status: Status;
	thread: string | null;
	startedAt: string | null;
	completedAt: string | null;
	executionTime: number | null;
	message: string | null;
	/** Tests: failing rows. */
	failures: number | null;
}

export interface RunDetail {
	summary: RunSummary;
	results: NodeResult[];
	log: string[];
	criticalPath: string[];
	gitCommit: string | null;
	/** Per errored, failed or warned node: how many of this run's skipped nodes are downstream. */
	skippedDownstream: Record<string, string[]>;
	/** Per log line, the node its event was about; empty for runs stored before loupe kept it. */
	logNodes: (string | null)[];
	/** Local runs: loupe's copy of this run's manifest and run_results, for --state. */
	statePath: string | null;
	/** The parsed log (ruling 13); empty for runs stored before loupe kept it, which show `log`. */
	logLines: LogLine[];
	/** Query id, rows and bytes per node, where known (ruling 15). */
	costs: Record<string, NodeCost>;
}

/** One parsed log line of a run. Debug events are not kept. */
export interface LogLine {
	ts: string | null;
	/** A result that warned or failed counts as warn or error, even when dbt logged it at info. */
	level: 'info' | 'warn' | 'error';
	/** dbt's event code, e.g. "Q007" or "1097" */
	code: string | null;
	/** dbt's event name, e.g. "LogTestResult" */
	event: string | null;
	uniqueId: string | null;
	message: string;
}

export interface NodeCost {
	/** The warehouse's query id; no account URL is known, so it is copied, not linked. */
	queryId: string | null;
	rowsAffected: number | null;
	bytes: number | null;
}

// ---- Insights, freshness history, Diagnostics (Wave 6) ----

/** Ruling 25: the newest prod run sharing at least half of the run's nodes, else the newest
 * run of another source that does. */
export interface CompareDefault {
	runId: RunId;
	source: string;
	/** nodes both runs have */
	shared: number;
	/** nodes this run has */
	total: number;
}

export interface Insights {
	/** 'local' or a location's name */
	source: string;
	/** sources with stored results, 'local' first */
	sources: string[];
	/** start of the current 14-day window */
	since: string;
	nodes: NodeInsight[];
}

export interface NodeInsight {
	uniqueId: string;
	name: string;
	resourceType: string;
	/** results in the last 14 days, skipped ones left out */
	runs: number;
	medianSecs: number | null;
	/** the 14 days before */
	prevMedianSecs: number | null;
	/** medianSecs / prevMedianSecs - 1 */
	change: number | null;
	/** 0 to 1 */
	failRate: number;
	/** status flips between pass and fail over the newest 20 results */
	flips: number;
	/** execution time summed over 14 days */
	totalSecs: number;
	lastStatus: Status;
	lastAt: string | null;
	lastRunId: RunId;
	cost: NodeCost;
}

export interface FreshnessHistory {
	/** 'local' first */
	sources: string[];
	/** an imported source when there is one, else 'local' */
	defaultSource: string | null;
	tables: FreshnessSeries[];
}

export interface FreshnessSeries {
	source: string;
	uniqueId: string;
	name: string;
	warnAfter: number | null;
	errorAfter: number | null;
	/** oldest first, at most 30 */
	points: FreshnessPoint[];
}

export interface FreshnessPoint {
	checkedAt: string;
	status: string;
	maxLoadedAt: string | null;
	ageSecs: number | null;
}

export interface Diagnostics {
	since: string;
	/** errors first, then by count */
	groups: DiagnosticGroup[];
}

export interface DiagnosticGroup {
	/** '' when the lines had no code */
	code: string;
	event: string | null;
	level: 'warn' | 'error';
	count: number;
	/** the newest line's message */
	sample: string;
	/** at most 12 */
	nodes: { uniqueId: string; name: string }[];
	nodeCount: number;
	/** 'local' and location names */
	sources: string[];
	lastRunId: RunId;
	lastAt: string | null;
}

export interface NodeHistoryEntry {
	runStartedAt: string | null;
	runId: RunId;
	command: string;
	status: Status;
	executionTime: number | null;
	completedAt: string | null;
	/** The run's source: 'local' or an artifact location's name. */
	source: string;
}

export interface QueryResult {
	target: string | null;
	ranAt: string;
	deferPath: string | null;
	relation: string | null;
	columns: string[];
	rows: unknown[][];
	elapsedMs: number;
	/** The rows filled the limit, so there may be more. */
	truncated: boolean;
	/** The limit the query ran with. */
	limit: number;
}

export interface RefName {
	kind: 'ref' | 'source';
	name: string;
	/** Columns from the index, for column completion. */
	columns: RefColumn[];
}

export interface RefColumn {
	name: string;
	dataType: string | null;
}

/** One SQL editor's show slot: a new show for the same editor cancels the previous one. */
export type ShowEditor = 'sql' | 'compile' | 'preview';

/** The error text of a cancelled show or compile. */
export const SHOW_CANCELLED = 'Query cancelled.';

/** A console query in the SQL page's history, newest first. */
export interface QueryHistoryEntry {
	sql: string;
	/** When it last ran. */
	ranAt: string;
	/** null when it failed before dbt returned, or for queries from before loupe kept it. */
	elapsedMs: number | null;
	/** null when the query failed. */
	rows: number | null;
	/** The rows filled the limit, so `rows` is a lower bound ("100+ rows"). */
	truncated: boolean;
}

/** Everything the command bar completes from. */
export interface Completions {
	nodes: CompletionNode[];
	tags: string[];
	/** Folders holding project files, e.g. "models/marts/finance". */
	folders: string[];
	packages: string[];
	materializations: string[];
	/** Names from selectors.yml */
	selectors: string[];
	/** Macro names for run-operation */
	macros: string[];
	targets: string[];
}

export interface CompletionNode {
	name: string;
	resourceType: string;
	path: string | null;
	/** What to type to select it: the name, `source:src.table` or `exposure:name`. */
	selector: string;
}

// ---- Changes (plan Task 2, changes spec §1 and §2) ----

/** What the Changes page compares with. Default 'branch'. 'myDev' is the manifest of your last
 * successful local build or run in loupe (spec D9). */
export type ChangeBaseKind = 'uncommitted' | 'branch' | 'production' | 'myDev';
export type BuildWhich = 'changed' | 'impacted' | 'outstanding';
export type ChangesPhase = 'idle' | 'waiting' | 'computing' | 'ready' | 'error';
/** Why computing failed (ruling 17); each kind has its own empty state. */
/** 'noMyDevSnapshot' is an empty state, not a failure: no successful build in loupe yet. */
export type ChangesErrorKind = 'notGit' | 'noCommits' | 'shallow' | 'onDefaultBranch' | 'noProdManifest' | 'noMyDevSnapshot' | 'offline' | 'dbt';
export type ChangeKind = 'added' | 'modified' | 'deleted' | 'renamed' | 'disabled';
export type ImpactFlag = 'failing' | 'incremental' | 'untested' | 'exposure' | 'notBuilt';
/** git's letters; '?' is untracked. */
export type FileStatus = 'A' | 'M' | 'D' | 'R' | '?';

/** Returned by getChanges at once and carried by onChangesUpdated whenever it changes. */
export interface ChangesState {
	state: ChangesPhase;
	/** The selected base. */
	kind: ChangeBaseKind;
	/** Bases that can be computed here: no git repo leaves 'production' and 'myDev'; 'myDev'
	 * is always offered. */
	availableKinds: ChangeBaseKind[];
	/** While 'waiting': the active run's label, e.g. "build 37/212". */
	waitingFor: string | null;
	/** While 'error': written for the user. */
	error: string | null;
	errorKind: ChangesErrorKind | null;
	/** errorKind 'dbt': dbt's output, for a <details>. */
	dbtOutput: string | null;
	/** The manifest reloaded after `set` was computed: call getChanges again (page mounted only). */
	stale: boolean;
	/** The last computed set; kept (dimmed) while waiting, computing or stale. */
	set: ChangeSet | null;
}

export interface BuildEstimate {
	parallel: number;
	serial: number;
	timed: number;
	total: number;
}

export interface BuildCheck {
	causes: string[];
	uniqueId: string;
	state: 'verified' | 'untested' | 'failed' | 'stale' | 'unavailable' | 'unknown' | 'indirect' | 'incomplete';
	runId: RunId | null;
}

export interface ChangeSet {
	plan: Record<BuildWhich, BuildEstimate> & { checks: BuildCheck[]; command: string | null };
	base: ChangeBase;
	/** Added, modified and renamed first, then deleted and disabled. */
	roots: ChangeNode[];
	/** Everything downstream of the roots, roots excluded. */
	impact: ImpactNode[];
	/** Unique ids of the exposures reached. */
	exposures: string[];
	/** Empty for production. */
	files: ChangedFile[];
	/** Changed files that map to no node ("n changed files dbt doesn't count"). */
	unmappedFiles: ChangedFile[];
	computedAt: string;
	/** generated_at of the manifest the set was computed from. */
	manifestAt: string | null;
	command: ChangeCommand;
}

export interface ChangeBase {
	kind: ChangeBaseKind;
	/** The muted line under the base control. */
	label: string;
	sha: string | null;
	/** e.g. "origin/main" */
	defaultBranch: string | null;
	commitsAhead: number | null;
	uncommittedFiles: number | null;
	/** production: the manifest.json path */
	manifestPath: string | null;
	/** production: manifest age in seconds; warn above 24 h */
	manifestAge: number | null;
	/** production: changes merged since you branched also show */
	includesMergedNote: boolean;
	/** myDev: when the snapshot was last updated. Each successful build merges in the nodes it built. */
	snapshotAt: string | null;
	/** myDev: the run that last updated it */
	snapshotRunId: number | null;
	/** myDev: that run's command while it is stored (shown as its link); null when it is gone */
	snapshotRunCommand: string | null;
}

export interface BuildStatus {
	state: 'current' | 'modified' | 'upstream' | 'never' | 'unavailable';
	runId: number | null;
	at: string | null;
	failed: boolean;
	before: string | null;
	after: string | null;
	columns: ColumnChange[];
}

export interface ColumnChange {
	name: string;
	kind: 'added' | 'removed' | 'retyped';
	before: string | null;
	after: string | null;
}

export interface ChangeNode {
	yamlPaths?: string[];
	columnChanges: ColumnChange[];
	uniqueId: string;
	name: string;
	resourceType: string;
	change: ChangeKind;
	path: string | null;
	/** renamed: the old file path */
	renamedFrom: string | null;
	latestStatus: Status | null;
	/** Its attached tests in their latest local results (none for deleted and disabled nodes). */
	tests: TestCounts;
}

export interface ImpactNode {
	uniqueId: string;
	name: string;
	resourceType: string;
	materialization: string | null;
	/** Shortest distance from any root; 1 = direct child. */
	depth: number;
	/** Names of the roots it is reached from. */
	via: string[];
	/** Its attached tests in their latest local results. */
	tests: TestCounts;
	latestStatus: Status | null;
	flags: ImpactFlag[];
}

export interface ChangedFile {
	status: FileStatus;
	/** Relative to the project folder. */
	path: string;
	oldPath: string | null;
}

/** One changed file's diff against the change set's git base. */
export interface FileDiff {
	file: ChangedFile;
	/** short sha of the base commit */
	base: string;
	/** unified diff text; empty when the content is the same */
	text: string;
	binary: boolean;
	/** cut at the size cap */
	truncated: boolean;
}

/** The exact commands the Build buttons start, without defer flags. */
export interface ChangeCommand {
	changed: string;
	impacted: string;
	/** What "with defer" adds, e.g. --defer --favor-state --state <folder>; null without a
	 * production manifest. */
	defer: string | null;
	/** Whether "with defer" starts on: the project's defer toggle is on and a production
	 * manifest is set (ruling 23). */
	deferDefault: boolean;
	/** The impacted set as one selector: state:modified+ --state <base folder>. */
	stateSelector: string;
}

export interface ChangesUpdated {
	projectId: ProjectId;
	state: ChangesState;
}

// ---- Compare with prod (compare spec D1 to D8) ----

/** Where a compare's key came from (D4). 'snapshotId' is dbt_scd_id. */
export type KeySource = 'primaryKey' | 'uniqueKey' | 'tests' | 'snapshotId';
export type DiffPhase = 'idle' | 'queued' | 'running';

export interface DiffColumnType {
	name: string;
	dataType: string;
}

/** One shared column. With a key, mismatches over matched keys (null: retyped, not compared
 * value by value). Without a key, nulls and distinct values per side. */
export interface DiffColumn {
	/** the dev name */
	name: string;
	/** the prod name: equal, or equal up to case */
	prodName: string;
	/** matched keys whose value differs; counted in the sample when sampled */
	mismatches: number | null;
	devNulls: number | null;
	prodNulls: number | null;
	devDistinct: number | null;
	prodDistinct: number | null;
}

/** What one compare found (D6). */
export interface DiffResult {
	dialect: string;
	devRelation: string;
	prodRelation: string | null;
	/** false: not in prod yet; only devRows is set */
	inProd: boolean;
	devRows: number;
	prodRows: number | null;
	/** as dev names them; empty when rows were not matched by key */
	key: string[];
	/** the same columns as prod names them */
	keyProd: string[];
	keySource: KeySource | null;
	/** why an inferred key was not used: a key column missing on one side, or duplicate keys */
	keyNote: string | null;
	/** 10 when both sides read the same 10% of keys; null when every row was read. Sampled,
	 * added/removed/changed/matched, mismatches and duplicates are counts in the sample
	 * (ruling 27); the row and NULL-key counts are full. */
	samplePct: number | null;
	/** rows with a NULL in a key column, left out of the matching */
	devNullKeys: number | null;
	prodNullKeys: number | null;
	/** keys occurring more than once; when any, the keyed counts are withheld */
	devDuplicateKeys: number | null;
	prodDuplicateKeys: number | null;
	/** the columns this compare left out because the user ignores them */
	ignored: string[];
	approxDistinct: boolean;
	columnsAdded: DiffColumnType[];
	columnsRemoved: DiffColumnType[];
	columnsRetyped: { name: string; devType: string; prodType: string }[];
	added: number | null;
	removed: number | null;
	changed: number | null;
	matched: number | null;
	/** shared columns in dev order; with a key, the key columns are left out */
	columns: DiffColumn[];
	/** when the dev build the compare read finished */
	devBuiltAt: string | null;
}

/** A stored compare, the latest per node (D7). */
export interface StoredDiff {
	ranAt: string;
	devRunId: RunId | null;
	prodGeneratedAt: string | null;
	/** why it is stale ("Rebuilt since this compare", "Edited since this compare"); null while current */
	stale: string | null;
	/** stale because of a newer build: when it finished */
	rebuiltAt: string | null;
	result: DiffResult;
}

/** What a drill-down lists. */
export type DrillWhat = { kind: 'column'; column: string } | { kind: 'added' } | { kind: 'removed' };

export interface DiffNode {
	uniqueId: string;
	/** why Compare can't run (D3), shown in place of the button */
	blocked: string | null;
	blockedDetail: string | null;
	/** the key a compare would use; empty when none was found */
	key: string[];
	keySource: KeySource | null;
	/** columns the user ignores; the next compare leaves them out */
	ignored: string[];
	phase: DiffPhase;
	/** the last compare failed: dbt's error; nothing was stored */
	error: string | null;
	cancelled: boolean;
	result: StoredDiff | null;
}

export interface DiffResults {
	/** a production manifest is set; without one Compare is not offered */
	prodConfigured: boolean;
	prodManifestAt: string | null;
	nodes: DiffNode[];
}

// ---- Health (plan Task 2, changes spec §3) ----

export type HealthCheckKind = 'connection' | 'freshness' | 'drift' | 'catalog';
/** 'none' renders with the skipped glyph plus text ("not run", "not configured"). */
export type HealthStatus = 'success' | 'warn' | 'error' | 'none';
export type DriftKind = 'missingInWarehouse' | 'typeDiffers' | 'notBuilt' | 'undocumented';

export interface HealthState {
	connection: HealthResult<ConnectionPayload> | null;
	freshness: HealthResult<FreshnessPayload> | null;
	drift: HealthResult<DriftPayload> | null;
	/** Sources with a freshness config. 0 disables Run with the spec text. */
	freshnessConfigured: number;
	sourceCount: number;
	/** The 10 sources with the most downstream models. */
	topSources: TopSource[];
	/** A check running now; the previous result stays visible. */
	running: HealthRunning | null;
}

export interface HealthResult<P> {
	kind: HealthCheckKind;
	ranAt: string;
	status: HealthStatus;
	/** One line for the status list, e.g. "ok, snowflake dev". */
	summary: string;
	payload: P;
}

export interface HealthRunning {
	kind: HealthCheckKind;
	runId: RunId;
	/** null while queued behind another run */
	startedAt: string | null;
}

export interface TopSource {
	uniqueId: string;
	name: string;
	/** Downstream model count. */
	downstream: number;
}

export interface ConnectionPayload {
	target: string | null;
	adapter: string | null;
	message: string;
	/** On failure: the last 50 log lines. */
	logTail: string[] | null;
}

export interface FreshnessPayload {
	/** Sorted by age / error limit, descending. */
	rows: FreshnessRow[];
	unconfigured: number;
}

export interface FreshnessRow {
	uniqueId: string;
	/** "source_name.table_name" */
	name: string;
	/** dbt's word: pass | warn | error | runtime error */
	status: string;
	maxLoadedAt: string | null;
	ageSecs: number | null;
	/** seconds */
	warnAfter: number | null;
	/** seconds */
	errorAfter: number | null;
	/** why a runtime-error source could not be checked, from dbt's error */
	message?: string | null;
}

export interface DriftPayload {
	catalogAt: string | null;
	/** A reported node was built after the catalog was generated. */
	stale: boolean;
	rows: DriftRow[];
}

export interface DriftRow {
	uniqueId: string;
	name: string;
	/** original_file_path, for the folder filter */
	path: string | null;
	kind: DriftKind;
	column: string | null;
	yamlType: string | null;
	warehouseType: string | null;
}

// ---- artifact locations (plan Task 2, locations spec) ----

/** Where a variable's value comes from, highest first. 'process' is loupe's own environment. */
export type EnvSource = 'override' | 'dotenv' | 'process' | 'default' | 'unset';

export interface EnvVar {
	name: string;
	/** looks like a password, key or token: the value only through revealEnvVar */
	secret: boolean;
	source: EnvSource;
	/** what dbt gets; null when secret or unset */
	value: string | null;
	/** without the override */
	baseSource: EnvSource;
	baseValue: string | null;
	/** literal default of env_var('NAME', 'default') */
	default: string | null;
	/** a default dbt evaluates, as written (e.g. target.database) */
	fallback: string | null;
	/** project files that read it (a few) */
	files: string[];
	/** env_var() calls; 0 for an override the project no longer reads */
	uses: number;
}

export interface EnvState {
	/** overridden first, then by name */
	vars: EnvVar[];
	dotenvPath: string | null;
	overrides: number;
}

export interface ArtifactLocation {
	/** 1 to 24 characters from [a-z0-9-]; the runs' `source`. */
	name: string;
	path: string;
	/** false: show "not found, skipped". */
	exists: boolean;
	lastScanAt: string | null;
	lastSuccessAt: string | null;
	lastScan: ScanReport | null;
}

export interface ScanReport {
	imported: number;
	skippedFiles: number;
	firstError: string | null;
}

export interface RunUpdate {
	projectId: ProjectId;
	runId: RunId;
	seq: number;
	nodes: Record<string, Status>;
	log: string[];
	summary: RunSummary;
	finished: boolean;
}

export interface IndexUpdated {
	projectId: ProjectId;
	parseError: string | null;
}

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
	if (!inTauri) {
		const { mockCall } = await import('./mock');
		return mockCall<T>(cmd, args);
	}
	return invoke<T>(cmd, args);
}

async function on<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
	if (!inTauri) {
		const { mockListen } = await import('./mock');
		return mockListen(event, handler as (p: unknown) => void);
	}
	return listen<T>(event, (e) => handler(e.payload));
}

export const api = {
	listProjects: () => call<Project[]>('list_projects'),
	addFolder: (path: string) => call<Project[]>('add_folder', { path }),
	removeProject: (projectId: ProjectId) => call<void>('remove_project', { projectId }),
	getProject: (projectId: ProjectId) => call<ProjectDetail>('get_project', { projectId }),
	projectHome: (projectId: ProjectId) => call<ProjectHome>('project_home', { projectId }),
	setTarget: (projectId: ProjectId, target: string | null) =>
		call<void>('set_target', { projectId, target }),
	setDefer: (projectId: ProjectId, statePath: string | null, enabled: boolean) =>
		call<void>('set_defer', { projectId, statePath, enabled }),
	buildDiff: (projectId: ProjectId, runId: RunId, uniqueId: string) =>
		call<{ field: string; before: string; after: string }[]>('build_diff', { projectId, runId, uniqueId }),
	buildStatus: (projectId: ProjectId, uniqueId: string | null = null) =>
		call<Record<string, BuildStatus>>('build_status', { projectId, uniqueId }),
	resourceTree: (projectId: ProjectId) => call<TreeItem[]>('resource_tree', { projectId }),
	search: (projectId: ProjectId, query: string) => call<SearchHit[]>('search', { projectId, query }),
	getNode: (projectId: ProjectId, uniqueId: string) =>
		call<NodeDetail>('get_node', { projectId, uniqueId }),
	getLineage: (projectId: ProjectId, uniqueId: string, up: number, down: number) =>
		call<Lineage>('get_lineage', { projectId, uniqueId, up, down }),
	columnLineage: (projectId: ProjectId, uniqueId: string, column: string) =>
		call<ColumnLineage>('column_lineage', { projectId, uniqueId, column }),
	/** The nodes `dbt ls --select <select>` gives and the edges between them (ruling 16). */
	selectLineage: (projectId: ProjectId, select: string) => call<Lineage>('select_lineage', { projectId, select }),
	refreshLineage: (projectId: ProjectId) => call<RunId>('refresh_lineage', { projectId }),
	runCommand: (projectId: ProjectId, command: string) =>
		call<RunId>('run_command', { projectId, command }),
	cancelRun: (runId: RunId) => call<void>('cancel_run', { runId }),
	activeRun: (projectId: ProjectId) => call<LiveRun | null>('active_run', { projectId }),
	listRuns: (projectId: ProjectId) => call<RunSummary[]>('list_runs', { projectId }),
	agentClients: () => call<CodingAgent[]>('agent_clients'),
	queryContext: (projectId: ProjectId, question: string, descriptions: boolean) =>
		call<QueryContext>('query_context', { projectId, question, descriptions }),
	draftQuery: (projectId: ProjectId, options: QueryRequest) => call<QueryDraft>('draft_query', { projectId, options }),
	investigation: (projectId: ProjectId, runId: RunId) =>
		call<Investigation>('investigation', { projectId, runId }),
	summarizeRun: (projectId: ProjectId, runId: RunId, agent: CodingAgent, request: string) =>
		call<AgentReport>('summarize_run', { projectId, runId, agent, request }),
	cancelSummary: (request: string) => call<void>('cancel_summary', { request }),
	handoffRun: (projectId: ProjectId, runId: RunId, agent: CodingAgent) =>
		call<void>('handoff_run', { projectId, runId, agent }),
	getRun: (runId: RunId) => call<RunDetail>('get_run', { runId }),
	/** A running run's node results only (no log), for the live poll; null once it is not live. */
	liveResults: (runId: RunId) => call<NodeResult[] | null>('live_results', { runId }),
	/** The run to compare with first (ruling 25), with the overlap that chose it. */
	compareDefault: (runId: RunId) => call<CompareDefault | null>('compare_default', { runId }),
	/** null picks prod when there is one, else local (ruling 12). */
	getInsights: (projectId: ProjectId, source: string | null) => call<Insights>('get_insights', { projectId, source }),
	getFreshnessHistory: (projectId: ProjectId) => call<FreshnessHistory>('get_freshness_history', { projectId }),
	/** Log warnings and errors of the last 14 days, local and imported, by event code. */
	getDiagnostics: (projectId: ProjectId) => call<Diagnostics>('get_diagnostics', { projectId }),
	nodeHistory: (projectId: ProjectId, uniqueId: string) =>
		call<NodeHistoryEntry[]>('node_history', { projectId, uniqueId }),
	/** Runs outside the dbt lock; a new preview cancels the previous one (SHOW_CANCELLED). */
	preview: (projectId: ProjectId, uniqueId: string, limit: number) =>
		call<QueryResult>('preview', { projectId, uniqueId, limit }),
	/** Runs outside the dbt lock; a new query cancels the previous one (SHOW_CANCELLED). */
	runSql: (projectId: ProjectId, sql: string, limit: number) =>
		call<QueryResult>('run_sql', { projectId, sql, limit }),
	/** `dbt compile --inline`: the SQL the query sends. */
	compileSql: (projectId: ProjectId, sql: string) => call<string>('compile_sql', { projectId, sql }),
	/** Stops the editor's running show or compile; its call fails with SHOW_CANCELLED. */
	cancelShow: (projectId: ProjectId, editor: ShowEditor) => call<void>('cancel_show', { projectId, editor }),
	queryHistory: (projectId: ProjectId) => call<QueryHistoryEntry[]>('query_history', { projectId }),
	/** Keeps an edited query in the history without running it (a no-op if it is there). */
	saveQuery: (projectId: ProjectId, sql: string) => call<void>('save_query', { projectId, sql }),
	listRefs: (projectId: ProjectId) => call<RefName[]>('list_refs', { projectId }),
	getMacro: (projectId: ProjectId, uniqueId: string) => call<MacroDetail>('get_macro', { projectId, uniqueId }),
	openInEditor: (projectId: ProjectId, uniqueId: string) =>
		call<void>('open_in_editor', { projectId, uniqueId }),
	/** http(s) and mailto only; opens in the system browser. */
	openUrl: (url: string) => call<void>('open_url', { url }),
	projectFiles: (projectId: ProjectId) => call<ProjectFile[]>('project_files', { projectId }),
	openProjectInEditor: (projectId: ProjectId) => call<void>('open_project_in_editor', { projectId }),
	completions: (projectId: ProjectId) => call<Completions>('completions', { projectId }),
	/** Runs dbt-score now; null when the project doesn't declare it. */
	runDbtScore: (projectId: ProjectId) => call<ScoreSummary | null>('run_dbt_score', { projectId }),

	/** The current state at once; computes in the background when `refresh` or stale. Progress
	 * arrives through onChangesUpdated. */
	getChanges: (projectId: ProjectId, refresh: boolean) =>
		call<ChangesState>('get_changes', { projectId, refresh }),
	setChangeBase: (projectId: ProjectId, kind: ChangeBaseKind) =>
		call<void>('set_change_base', { projectId, kind }),
	/** Only for a path in the current set's files, against its git base. */
	getFileDiff: (projectId: ProjectId, path: string) => call<FileDiff>('get_file_diff', { projectId, path }),
	/** Refuses unless the set is ready. `defer`: the page's "with defer" checkbox; left out, it
	 * follows the project's defer toggle (ruling 23). */
	buildChanges: (projectId: ProjectId, which: BuildWhich, defer?: boolean) =>
		call<RunId>('build_changes', { projectId, which, defer: defer ?? null }),
	/** Compare with prod for the current change set's models: guards, keys, stored results. */
	diffResults: (projectId: ProjectId) => call<DiffResults>('diff_results', { projectId }),
	/** Runs outside the dbt lock, one per project at a time (others queue). Fails with the
	 * guard's reason, dbt's error, or SHOW_CANCELLED. */
	compareModel: (projectId: ProjectId, uniqueId: string) => call<StoredDiff>('compare_model', { projectId, uniqueId }),
	cancelDiff: (projectId: ProjectId, uniqueId: string) => call<void>('cancel_diff', { projectId, uniqueId }),
	/** A SQL workbench query from the stored compare: the keys where `column` differs (dev and
	 * prod side by side), or the rows only in dev ('added') or only in prod ('removed'). */
	diffDrillSql: (projectId: ProjectId, uniqueId: string, what: DrillWhat) =>
		call<string>('diff_drill_sql', { projectId, uniqueId, kind: what.kind, column: what.kind === 'column' ? what.column : null }),
	/** The columns a model's compares leave out (volatile load timestamps); from the next compare. */
	setDiffIgnored: (projectId: ProjectId, uniqueId: string, columns: string[]) =>
		call<void>('set_diff_ignored', { projectId, uniqueId, columns }),
	/** Starts the check as a run; 'drift' computes at once and returns null. */
	runHealthCheck: (projectId: ProjectId, kind: HealthCheckKind) =>
		call<RunId | null>('run_health_check', { projectId, kind }),
	getHealth: (projectId: ProjectId) => call<HealthState>('get_health', { projectId }),
	listLocations: (projectId: ProjectId) => call<ArtifactLocation[]>('list_locations', { projectId }),
	/** Returns the updated list. */
	addLocation: (projectId: ProjectId, name: string, path: string) =>
		call<ArtifactLocation[]>('add_location', { projectId, name, path }),
	/** Returns the updated list; runs already imported stay. */
	removeLocation: (projectId: ProjectId, name: string) =>
		call<ArtifactLocation[]>('remove_location', { projectId, name }),
	syncLocations: (projectId: ProjectId) => call<ScanReport>('sync_locations', { projectId }),
	/** The variables the project reads and loupe's overrides; secret values masked. */
	getEnv: (projectId: ProjectId) => call<EnvState>('get_env', { projectId }),
	/** null removes the override. dbt re-parses with the new value. */
	setEnvOverride: (projectId: ProjectId, name: string, value: string | null) =>
		call<EnvState>('set_env_override', { projectId, name, value }),
	/** The value dbt gets, also for secret names. */
	revealEnvVar: (projectId: ProjectId, name: string) => call<string | null>('reveal_env_var', { projectId, name }),

	onRunUpdate: (handler: (u: RunUpdate) => void) => on<RunUpdate>('run-update', handler),
	onIndexUpdated: (handler: (u: IndexUpdated) => void) => on<IndexUpdated>('index-updated', handler),
	onChangesUpdated: (handler: (u: ChangesUpdated) => void) => on<ChangesUpdated>('changes-updated', handler)
};
