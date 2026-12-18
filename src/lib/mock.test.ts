import { describe, expect, it } from 'vitest';
import type { QueryContext, QueryDraft, AgentReport, ChangeSet, ImpactFlag, NodeDetail, ProjectDetail, ProjectHome, RunDetail, RunSummary } from './api';
import { mockCall, mockDefaultChangeSet } from './mock';

describe('mock contract (plan Task 2)', () => {
	it('previews metadata and drafts SQL without running a query', async () => {
		const args = { projectId: 1, question: 'Count orders by status' };
		expect(await mockCall('agent_clients', {})).toEqual(['codex', 'claude']);
		const context = await mockCall<QueryContext>('query_context', args);
		expect(context.assets.join('')).not.toContain('description');
		const history = await mockCall('query_history', args);
		const draft = await mockCall<QueryDraft>('draft_query', { projectId: 1, options: { context, ...args } });
		expect(draft.sql).toContain("ref('stg_orders')");
		expect(await mockCall('query_history', args)).toEqual(history);
	});
	it('drafts a metadata check for a yes/no question and a loop for repeated counts', async () => {
		const draft = (question: string) => mockCall<QueryDraft>('draft_query', { projectId: 1, options: { question } });
		const check = await draft('do all sources have an application_component_id?');
		expect(check.sql).toContain('information_schema.columns');
		expect(check.sql).toContain('application_component_id');
		expect((await draft('Count rows across all sources')).sql).toContain('{% for tbl in tables %}');
	});
	it('summarizes a saved run in the embedded demo', async () => {
		const [run] = await mockCall<RunSummary[]>('list_runs', { projectId: 1 });
		const report = await mockCall<AgentReport>('summarize_run', { projectId: 1, runId: run.id });
		expect(report.summary).toContain('#' + run.id);
		expect(report.evidence).toBeTruthy();
		expect(report.nextStep).toBeTruthy();
	});
	it('isolates the project missing dbt from the working project', async () => {
		const args = { projectId: 2 };
		const detail = await mockCall<ProjectDetail>('get_project', args);
		expect(detail.project.id).toBe(2);
		expect(detail.project.dbt.found).toBe(false);
		expect((await mockCall<ProjectHome>('project_home', args)).recentRuns).toEqual([]);
		for (const cmd of ['resource_tree', 'project_files', 'list_runs', 'list_locations'])
			expect(await mockCall(cmd, args)).toEqual([]);
		await expect(mockCall('run_command', args)).rejects.toThrow();
	});
	it('the default ChangeSet type-checks and has every flag', () => {
		const set: ChangeSet = mockDefaultChangeSet();
		const flags = new Set(set.impact.flatMap((n) => n.flags));
		const every: ImpactFlag[] = ['failing', 'incremental', 'untested', 'exposure', 'notBuilt'];
		for (const f of every) expect(flags.has(f), f).toBe(true);
		expect(set.impact).toHaveLength(40);
		expect(new Set(set.impact.map((n) => n.depth))).toEqual(new Set([1, 2, 3, 4]));
		expect(set.roots.filter((r) => r.change === 'added')).toHaveLength(1);
		expect(set.roots.filter((r) => r.change !== 'deleted' && r.change !== 'disabled')).toHaveLength(3);
		expect(set.unmappedFiles).toHaveLength(1);
		expect(new Set(set.impact.map((n) => n.uniqueId)).size).toBe(set.impact.length);
	});

	it('serves every new command', async () => {
		const changes = await mockCall<{ state: string; set: ChangeSet | null }>('get_changes', { projectId: 1, refresh: false });
		expect(changes.state).toBe('ready');
		const health = await mockCall<{ freshnessConfigured: number; drift: { payload: { rows: unknown[] } } }>('get_health', { projectId: 1 });
		// from the source nodes, as the source page shows them: raw.customers has no config
		expect(health.freshnessConfigured).toBe(2);
		expect(health.drift.payload.rows).toHaveLength(3);
		const locations = await mockCall<{ name: string }[]>('list_locations', { projectId: 1 });
		expect(locations.map((l) => l.name)).toEqual(['prod']);
		const runs = await mockCall<{ source: string }[]>('list_runs', { projectId: 1 });
		expect(runs.filter((r) => r.source === 'prod')).toHaveLength(2);
		expect(await mockCall('run_health_check', { projectId: 1, kind: 'drift' })).toBeNull();
	});

	it('serves the My dev base with its snapshot run (Wave 7)', async () => {
		await mockCall('set_change_base', { projectId: 1, kind: 'myDev' });
		const st = await mockCall<{ kind: string; availableKinds: string[]; set: ChangeSet }>('get_changes', { projectId: 1, refresh: false });
		await mockCall('set_change_base', { projectId: 1, kind: 'branch' });
		expect(st.kind).toBe('myDev');
		expect(st.availableKinds).toContain('myDev');
		expect(st.set.base.snapshotRunId).toBe(0);
		expect(st.set.base.snapshotRunCommand).toBe('build -s +fct_orders');
		expect(st.set.base.snapshotAt).toBeTruthy();
		expect(st.set.files).toHaveLength(0);
		const run = await mockCall<RunDetail>('get_run', { runId: 0 });
		expect(run.summary.status).toBe('success');
	});

	it('serves failures with their cause (Wave 1)', async () => {
		const run = await mockCall<RunDetail>('get_run', { runId: 1 });
		const failing = run.results.find((r) => r.status === 'fail')!;
		expect(failing.failures).toBe(3);
		expect(run.results.find((r) => r.status === 'error')!.message!.split('\n').length).toBeGreaterThan(3);
		expect(run.results.some((r) => r.status === 'skipped')).toBe(true);
		expect(run.skippedDownstream['model.jaffle.fct_orders']).toHaveLength(2);
		expect(run.statePath).toBeTruthy();
		expect(run.logNodes).toHaveLength(run.log.length);
		const prod = await mockCall<RunDetail>('get_run', { runId: 100 });
		expect(prod.summary.source).toBe('prod');
		expect(prod.skippedDownstream['model.jaffle.fct_orders']).toEqual(['model.jaffle.dim_customers']);
		expect(prod.statePath).toBeNull();
		const node = await mockCall<NodeDetail>('get_node', { projectId: 1, uniqueId: 'model.jaffle.fct_orders' });
		const test = node.tests.find((t) => t.status === 'fail')!;
		expect(test.failures).toBe(3);
		expect(test.compiledSql).toContain('having count(*) > 1');
		expect(test.lastRunId).toBe(1);
		expect(node.latest!.message).toContain('Database Error');
		const home = await mockCall<ProjectHome>('project_home', { projectId: 1 });
		expect(home.attention.every((a) => a.runId === 1)).toBe(true);
		expect(home.attention.map((a) => a.status)).toEqual(['error', 'fail', 'warn']);
		const runs = await mockCall<RunSummary[]>('list_runs', { projectId: 1 });
		expect(runs.find((r) => r.id === 1)!.firstFailure).toEqual({ uniqueId: 'model.jaffle.fct_orders', name: 'fct_orders' });
		// the model page agrees with itself: its latest run heads its history
		const history = await mockCall<{ runId: number; status: string }[]>('node_history', { projectId: 1, uniqueId: 'model.jaffle.fct_orders' });
		expect(history[0]).toMatchObject({ runId: node.latest!.runId, status: node.latest!.status });
	});
});

it('only sends build SQL when comparing one model', async () => {
	const uniqueId = 'model.jaffle.stg_orders';
	const overview = await mockCall<Record<string, import('./api').BuildStatus>>('build_status', { projectId: 1 });
	expect(overview[uniqueId]).toMatchObject({ state: 'modified', before: null });
	expect(overview['model.jaffle.fct_orders'].state).toBe('upstream');
	const detail = await mockCall<typeof overview>('build_status', { projectId: 1, uniqueId });
	expect(detail[uniqueId].before).toContain('as buyer_id');
	expect(detail[uniqueId].after).toContain('as customer_id');
});
