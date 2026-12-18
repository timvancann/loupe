import { expect, it } from 'vitest';
import { priorOutcomes, tracePaths } from './failureTrace';

it('traces upstream and downstream independently, keeping one shortest path even with cycles', () => {
	const paths = tracePaths('root', [
		['parent', 'root'], ['grand', 'parent'], ['parent', 'sibling'],
		['root', 'child'], ['child', 'dashboard'], ['root', 'dashboard'], ['dashboard', 'child']
	]);
	expect(paths.up.get('grand')).toEqual(['grand', 'parent', 'root']);
	expect(paths.down.get('dashboard')).toEqual(['root', 'dashboard']);
	expect(paths.down.has('sibling')).toBe(false);
	expect(paths.up.has('root')).toBe(false);
});

it('counts earlier outcomes only within the source, ignoring skips and later runs', () => {
	const row = (runId: number, status: string, source = 'prod') => ({
		runId, status, source, completedAt: '2026-01-0' + runId + 'T12:00:00Z', runStartedAt: null
	});
	const history = [row(1, 'pass'), row(2, 'success'), row(3, 'runtime error'), row(4, 'skipped'), row(5, 'fail', 'local'), row(6, 'error'), row(7, 'fail')];
	const run = { id: 6, source: 'prod', startedAt: '2026-01-06T11:00:00Z' };
	expect(priorOutcomes(history, run)).toEqual({ total: 3, failed: 1, lastSuccess: 2 });
	expect(priorOutcomes(history, { ...run, startedAt: null })).toBeNull();
});

it('traces a failed mock test to its failed model, without introducing sibling tests', async () => {
	const { mockCall } = await import('./mock');
	const id = 'test.jaffle.unique_fct_orders_order_id';
	const graph = await mockCall<import('./api').Lineage>('get_lineage', { projectId: 1, uniqueId: id, up: 100, down: 100 });
	expect(tracePaths(id, graph.edges).up.get('model.jaffle.fct_orders')).toEqual(['model.jaffle.fct_orders', id]);
	expect(graph.nodes.filter((n) => n.resourceType === 'test')).toHaveLength(1);
});
