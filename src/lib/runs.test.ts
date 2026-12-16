import { describe, expect, it } from 'vitest';
import type { NodeResult, RunDetail, RunSummary } from './api';
import { parseRunView, runResultHref, runViewHref } from './paths';
import { canRetry, durationDelta, failureLine, failureRows, firstCause, formatDelta, logLinesFor, median, rebuildCommand, reproduceCommand } from './runs';

const t0 = Date.parse('2026-12-10T10:00:00Z');
const run = (id: number, secs: number | null, opts: Partial<RunSummary> = {}): RunSummary => ({
	id,
	projectId: 1,
	command: 'build',
	target: null,
	deferred: false,
	status: 'success',
	startedAt: new Date(t0 + id * 3600e3).toISOString(),
	finishedAt: secs == null ? null : new Date(t0 + id * 3600e3 + secs * 1000).toISOString(),
	counts: {},
	total: null,
	source: 'local',
	gitSha: null,
	gitBranch: null,
	firstFailure: null,
	...opts
});
const result = (uniqueId: string, status: string, opts: Partial<NodeResult> = {}): NodeResult => ({
	uniqueId,
	name: uniqueId.split('.').at(-1)!,
	resourceType: uniqueId.split('.')[0],
	status,
	thread: null,
	startedAt: null,
	completedAt: null,
	executionTime: null,
	message: null,
	failures: null,
	...opts
});

describe('run deep links', () => {
	it('round trips tab and node, unique ids with dots and odd characters included', () => {
		const uid = 'test.jaffle.accepted_values_x__a&b=c.1f2e';
		const href = runResultHref(1, 7, uid);
		expect(href).toBe(`/project/1/runs/7?tab=results&node=${encodeURIComponent(uid).replaceAll('%20', '+')}`);
		const q = new URL(href, 'http://x').searchParams;
		expect(parseRunView(q)).toEqual({ tab: 'results', node: uid });
	});

	it('leaves out what is not set and ignores unknown tabs', () => {
		expect(runResultHref(1, 7)).toBe('/project/1/runs/7?tab=results');
		expect(runViewHref(1, 7, { tab: null, node: null })).toBe('/project/1/runs/7');
		expect(runViewHref(1, 7, { tab: 'log', node: 'model.a.b' })).toBe('/project/1/runs/7?tab=log&node=model.a.b');
		expect(parseRunView(new URLSearchParams('tab=nope&node='))).toEqual({ tab: null, node: null });
	});
});

describe('duration against the median', () => {
	it('takes the median of up to 10 earlier runs of the same command and source', () => {
		expect(median([3, 1, 2])).toBe(2);
		expect(median([4, 1, 2, 3])).toBe(2.5);
		expect(median([])).toBeNull();
		// newest first; ids are hours, so a higher id started later
		const runs = [
			run(20, 140),
			run(19, 100, { command: 'test' }),
			run(18, 100, { source: 'prod' }),
			run(17, 1, { status: 'cancelled' }),
			...Array.from({ length: 12 }, (_, i) => run(16 - i, i < 10 ? 100 : 1000))
		];
		expect(durationDelta(runs, runs[0])).toBeCloseTo(0.4);
		expect(formatDelta(durationDelta(runs, runs[0]))).toBe('+40%');
	});

	it('says nothing without a reference or within 10%', () => {
		expect(durationDelta([run(2, 50)], run(2, 50))).toBeNull();
		expect(durationDelta([run(2, null), run(1, 50)], run(2, null))).toBeNull();
		expect(formatDelta(0.05)).toBeNull();
		expect(formatDelta(-0.25)).toBe('-25%');
		expect(formatDelta(null)).toBeNull();
	});
});

describe('the cause of an error', () => {
	it('skips dbt headers, Snowflake codes and positions', () => {
		const sf =
			"Database Error in model fct_orders (models/marts/fct_orders.sql)\n  000904 (42000): SQL compilation error: error line 12 at position 4\n  invalid identifier 'PAYMENTS.AMOUNT'\n  compiled code at target/run/j/fct_orders.sql";
		expect(firstCause(sf)).toBe("invalid identifier 'PAYMENTS.AMOUNT'");
		expect(firstCause('Compilation Error in model x (models/x.sql)\n  Model "y" was not found')).toBe('Model "y" was not found');
		expect(firstCause('002003 (42S02): SQL compilation error:\nObject \'DB.S.T\' does not exist')).toBe("Object 'DB.S.T' does not exist");
		expect(firstCause('Binder Error: Referenced column "nope" not found')).toBe('Binder Error: Referenced column "nope" not found');
		expect(firstCause('Database Error in model x (models/x.sql)')).toBe('Database Error in model x (models/x.sql)');
		expect(firstCause(null)).toBe('');
		expect(firstCause('Warning in model stg_payments: 2 payments have a negative amount')).toBe('2 payments have a negative amount');
		expect(firstCause('Warning in test t (models/x.yml): got 3 results')).toBe('got 3 results');
	});

	it('says how many rows failed when the message is generic', () => {
		expect(failureLine({ message: 'Error', failures: 3 })).toBe('3 failing rows');
		expect(failureLine({ message: '', failures: 1 })).toBe('1 failing row');
		expect(failureLine({ message: 'Got 3 results, configured to fail if != 0', failures: 3 })).toBe('3 failing rows');
		expect(failureLine({ message: '2 payments are negative', failures: 2 })).toBe('2 payments are negative');
		expect(failureLine({ message: 'Error', failures: null })).toBe('Error');
	});
});

describe('failures block', () => {
	const detail = (results: NodeResult[], skipped: Record<string, string[]> = {}): RunDetail => ({
		summary: run(1, 10, { status: 'error' }),
		results,
		log: [],
		criticalPath: [],
		gitCommit: null,
		skippedDownstream: skipped,
		logNodes: [],
		statePath: null,
		logLines: [],
		costs: {}
	});

	it('lists failures before warnings with their cause and what they skipped', () => {
		const rows = failureRows(
			detail(
				[
					result('model.j.ok', 'success'),
					result('model.j.w', 'warn', { message: 'careful', completedAt: '1' }),
					result('test.j.t', 'fail', { message: 'Error', completedAt: '3', failures: 3 }),
					result('model.j.a', 'error', { message: 'Database Error in model a (models/a.sql)\n  real cause\n  line 3', completedAt: '2' }),
					result('model.j.b', 'skipped')
				],
				{ 'model.j.a': ['model.j.b'] }
			)
		);
		expect(rows.map((r) => r.result.name)).toEqual(['a', 't', 'w']);
		expect(rows[0].cause).toBe('real cause');
		expect(rows[0].full).toHaveLength(3);
		expect(rows[0].skipped.map((s) => s.name)).toEqual(['b']);
		expect(rows[1].cause).toBe('3 failing rows');
		expect(rows[1].full).toEqual([]); // the generic "Error" never replaces it
		expect(rows[1].skipped).toEqual([]);
		expect(rows[2].full).toEqual([]); // nothing more to show
	});
});

describe('follow-up actions', () => {
	it('retry applies to the newest local run only, when it failed', () => {
		const failed = run(3, 10, { status: 'error' });
		const imported = run(4, 10, { status: 'error', source: 'prod' });
		expect(canRetry([imported, failed, run(2, 10)], failed)).toBe(true);
		expect(canRetry([imported, failed], imported)).toBe(false);
		expect(canRetry([run(5, 10), failed], failed)).toBe(false);
		expect(canRetry([run(5, 10)], run(5, 10))).toBe(false);
	});

	it('reproduces a node with defer to the prod artifacts', () => {
		expect(reproduceCommand(result('model.j.fct_orders', 'error'), '/Users/me/prod')).toBe('build -s fct_orders --defer --state /Users/me/prod');
		expect(reproduceCommand(result('source.j.raw.orders', 'error'), "/a b/it's")).toBe(`build -s source:raw.orders --defer --state '/a b/it'\\''s'`);
	});

	it('finds the log lines of a node by the node they came with, continuation lines included', () => {
		const log = ['1 Running model fct_orders', '2 fct_orders_v2 ok', '3 Database Error', '  4 continued', '5 done'];
		const logNodes = ['model.j.fct_orders', 'model.j.fct_orders_v2', 'model.j.fct_orders', 'model.j.fct_orders', null];
		expect(logLinesFor({ log, logNodes }, 'model.j.fct_orders')).toEqual([log[0], log[2], log[3]]);
		// older runs: lines naming the id
		expect(logLinesFor({ log: ['x model.j.a', 'model.j.ab', 'a'], logNodes: [] }, 'model.j.a')).toEqual(['x model.j.a', 'model.j.ab']);
	});

	it('rebuilds failed and downstream from the kept state of a failed local run', () => {
		const d = (status: RunSummary['status'], statePath: string | null, source = 'local'): RunDetail => ({
			summary: run(1, 10, { status, source }),
			results: [],
			log: [],
			criticalPath: [],
			gitCommit: null,
			skippedDownstream: {},
			logNodes: [],
			statePath,
			logLines: [],
			costs: {}
		});
		expect(rebuildCommand(d('error', '/c/runs/1/state'))).toBe('build -s result:error+ result:fail+ --state /c/runs/1/state');
		expect(rebuildCommand(d('error', null))).toBeNull();
		expect(rebuildCommand(d('success', '/c'))).toBeNull();
		expect(rebuildCommand(d('error', '/c', 'prod'))).toBeNull();
	});
});
