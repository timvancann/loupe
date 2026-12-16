import { describe, expect, it } from 'vitest';
import type { GraphNode } from './api';
import { columnRows, lensCategory, pivotTrace, searchNodes, testRollup } from './lineage';

const node = (over: Partial<GraphNode> = {}): GraphNode => ({
	uniqueId: 'model.p.a',
	name: 'a',
	resourceType: 'model',
	materialized: 'table',
	status: null,
	layer: 'marts',
	hasHiddenParents: false,
	hasHiddenChildren: false,
	columns: ['id', 'amount', 'status'],
	scoreFailing: null,
	tests: { total: 0, failing: 0, run: 0 },
	...over
});

describe('test rollup', () => {
	it('no tests, none run, some fail, pass', () => {
		expect(testRollup({ total: 0, failing: 0, run: 0 })).toBe('none');
		expect(testRollup({ total: 3, failing: 0, run: 0 })).toBe('notRun');
		expect(testRollup({ total: 3, failing: 1, run: 1 })).toBe('fail');
		expect(testRollup({ total: 3, failing: 0, run: 3 })).toBe('pass');
	});

	it('a failure wins over tests that never ran', () => {
		expect(testRollup({ total: 5, failing: 2, run: 2 })).toBe('fail');
	});

	it('the tests lens gives each rollup a glyph, a word and a tone', () => {
		const fail = lensCategory(node({ tests: { total: 2, failing: 1, run: 2 } }), 'tests');
		expect(fail).toMatchObject({ key: 'fail', tone: 'err', glyph: 'error' });
		expect(fail.label).toMatch(/fail/);
		expect(lensCategory(node({ tests: { total: 2, failing: 0, run: 2 } }), 'tests')).toMatchObject({ key: 'pass', tone: 'ok', glyph: 'success' });
		expect(lensCategory(node({ tests: { total: 2, failing: 0, run: 0 } }), 'tests')).toMatchObject({ key: 'notRun', glyph: 'never' });
		const none = lensCategory(node(), 'tests');
		expect(none).toMatchObject({ key: 'none', glyph: 'skipped' });
		// every rollup has its own shape, so the lens never relies on colour alone
		const counts = [
			{ total: 0, failing: 0, run: 0 },
			{ total: 2, failing: 0, run: 0 },
			{ total: 2, failing: 0, run: 2 },
			{ total: 2, failing: 1, run: 2 }
		];
		const glyphs = counts.map((tests) => lensCategory(node({ tests }), 'tests').glyph);
		expect(glyphs.every(Boolean)).toBe(true);
		expect(new Set(glyphs).size).toBe(counts.length);
	});

	it('the dbt-score lens marks pass and fail with a glyph', () => {
		expect(lensCategory(node({ scoreFailing: true }), 'score')).toMatchObject({ key: 'fail', glyph: 'error' });
		expect(lensCategory(node({ scoreFailing: false }), 'score')).toMatchObject({ key: 'pass', glyph: 'success' });
	});

	it('the status lens shows source freshness as fresh or stale', () => {
		const src = (status: string | null) => node({ resourceType: 'source', status });
		expect(lensCategory(src('pass'), 'status')).toMatchObject({ key: 'fresh', glyph: 'success' });
		expect(lensCategory(src('warn'), 'status')).toMatchObject({ key: 'staleWarn', tone: 'warn', glyph: 'stale' });
		expect(lensCategory(src('error'), 'status')).toMatchObject({ key: 'staleError', tone: 'err', glyph: 'stale' });
		expect(lensCategory(src(null), 'status').key).toBe('none');
		// a running freshness check still shows as running
		expect(lensCategory(src('pass'), 'status', 'running').key).toBe('running');
	});
});

describe('canvas search', () => {
	it('matches names case-insensitively, in order; empty finds nothing', () => {
		const ns = [node({ uniqueId: 'x', name: 'stg_Orders' }), node({ uniqueId: 'y', name: 'fct_orders' }), node({ uniqueId: 'z', name: 'dim' })];
		expect(searchNodes(ns, 'ORDERS')).toEqual(['x', 'y']);
		expect(searchNodes(ns, '  ')).toEqual([]);
	});
});

describe('column re-centre', () => {
	it('a click starts a trace on that node and column', () => {
		expect(pivotTrace(null, 'model.p.b', 'amount')).toEqual({ node: 'model.p.b', column: 'amount' });
		expect(pivotTrace({ node: 'model.p.a', column: 'id' }, 'model.p.b', 'amount')).toEqual({ node: 'model.p.b', column: 'amount' });
	});

	it('clicking the traced column again ends the trace', () => {
		expect(pivotTrace({ node: 'model.p.b', column: 'amount' }, 'model.p.b', 'amount')).toBeNull();
	});

	it('the same column name on another node is a new trace', () => {
		expect(pivotTrace({ node: 'model.p.a', column: 'id' }, 'model.p.b', 'id')).toEqual({ node: 'model.p.b', column: 'id' });
	});

	it('rows: the traced columns, or all of them when expanded, traced ones kept', () => {
		const n = node();
		expect(columnRows(n, [], false)).toEqual([]);
		expect(columnRows(n, ['amount'], false)).toEqual(['amount']);
		expect(columnRows(n, ['amount'], true)).toEqual(['id', 'amount', 'status']);
		// a traced column the node doesn't list (catalog-only) still shows when expanded
		expect(columnRows(n, ['extra'], true)).toEqual(['id', 'amount', 'status', 'extra']);
	});
});
