import { describe, expect, it } from 'vitest';
import type { NodeInsight } from './api';
import { formatBytes, sortCounts, sortInsights } from './insights';

const n = (name: string, o: Partial<NodeInsight>): NodeInsight => ({
	uniqueId: `model.p.${name}`,
	name,
	resourceType: 'model',
	runs: 10,
	medianSecs: 10,
	prevMedianSecs: 10,
	change: 0,
	failRate: 0,
	flips: 0,
	totalSecs: 100,
	lastStatus: 'success',
	lastAt: null,
	lastRunId: 1,
	cost: { queryId: null, rowsAffected: null, bytes: null },
	...o
});

const nodes = [
	n('steady', { change: 0.05, totalSecs: 50 }),
	n('slower', { change: 0.4, medianSecs: 14, totalSecs: 140 }),
	n('much_slower', { change: 1.5, medianSecs: 25, totalSecs: 250 }),
	n('faster', { change: -0.5 }),
	n('new', { change: null, prevMedianSecs: null }),
	n('flaky', { flips: 4, failRate: 0.4 }),
	n('flakier', { flips: 6, failRate: 0.3 }),
	n('broken', { failRate: 1, flips: 0, runs: 3 }),
	n('broken_more_runs', { failRate: 1, flips: 0, runs: 8 }),
	n('never_timed', { totalSecs: 0, medianSecs: null })
];
const names = (xs: NodeInsight[]) => xs.map((x) => x.name);

describe('insights sorting', () => {
	it('lists nodes more than 10% slower, biggest change first', () => {
		expect(names(sortInsights(nodes, 'slower'))).toEqual(['much_slower', 'slower']);
	});
	it('lists flaky nodes by flips, then fail rate', () => {
		expect(names(sortInsights(nodes, 'flaky'))).toEqual(['flakier', 'flaky']);
	});
	it('lists failing nodes by fail rate, then runs', () => {
		expect(names(sortInsights(nodes, 'failing'))).toEqual(['broken_more_runs', 'broken', 'flaky', 'flakier']);
	});
	it('lists the most expensive by summed time, untimed left out', () => {
		const out = names(sortInsights(nodes, 'expensive'));
		expect(out.slice(0, 2)).toEqual(['much_slower', 'slower']);
		expect(out).not.toContain('never_timed');
		expect(out.at(-1)).toBe('steady');
	});
	it('counts per sort and leaves the input alone', () => {
		const before = names(nodes);
		expect(sortCounts(nodes)).toEqual({ slower: 2, flaky: 2, failing: 4, expensive: 9 });
		expect(names(nodes)).toEqual(before);
	});
	it('formats bytes', () => {
		expect(formatBytes(null)).toBeNull();
		expect(formatBytes(512)).toBe('512 B');
		expect(formatBytes(2048)).toBe('2.0 kB');
		expect(formatBytes(1.5e9)).toBe('1.5 GB');
		expect(formatBytes(340e6)).toBe('340 MB');
	});
});
