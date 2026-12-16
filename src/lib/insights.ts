// Insights (ruling 12): the backend gives per-node numbers, the page sorts them four ways.

import type { NodeInsight } from './api';

export type InsightSort = 'slower' | 'flaky' | 'failing' | 'expensive';

export const INSIGHT_SORTS: { id: InsightSort; label: string; ranks: string; empty: string }[] = [
	{
		id: 'slower',
		label: 'Got slower',
		ranks: 'Median duration of the last 14 days against the 14 before, more than 10% slower, biggest change first',
		empty: 'No node got more than 10% slower than in the 14 days before.'
	},
	{
		id: 'flaky',
		label: 'Flaky',
		ranks: 'Flips between passing and failing in the newest 20 results, most first',
		empty: 'No node flipped between passing and failing in its last 20 results.'
	},
	{ id: 'failing', label: 'Failing', ranks: 'Share of failed results in the last 14 days, highest first', empty: 'Nothing failed in the last 14 days.' },
	{ id: 'expensive', label: 'Most expensive', ranks: 'Total execution time over the last 14 days, highest first', empty: 'No timed results in the last 14 days.' }
];

/** Flakiness counts flips over this many newest results (the backend's FLAKY_WINDOW). */
export const FLAKY_WINDOW = 20;

/** Changes under 10% are noise (ruling 21). */
export const NOISE = 0.1;

const byName = (a: NodeInsight, b: NodeInsight) => a.name.localeCompare(b.name);

/** The nodes a sort lists, in its order:
 * - slower: more than 10% slower than the previous 14 days, biggest change first;
 * - flaky: any pass/fail flip, most flips first, then the higher fail rate;
 * - failing: any failure, highest fail rate first, then the most runs;
 * - expensive: most execution time summed over 14 days first. */
export function sortInsights(nodes: NodeInsight[], sort: InsightSort): NodeInsight[] {
	switch (sort) {
		case 'slower':
			return nodes
				.filter((n) => n.change != null && n.change > NOISE)
				.sort((a, b) => b.change! - a.change! || (b.medianSecs ?? 0) - (a.medianSecs ?? 0) || byName(a, b));
		case 'flaky':
			return nodes.filter((n) => n.flips > 0).sort((a, b) => b.flips - a.flips || b.failRate - a.failRate || byName(a, b));
		case 'failing':
			return nodes.filter((n) => n.failRate > 0).sort((a, b) => b.failRate - a.failRate || b.runs - a.runs || byName(a, b));
		case 'expensive':
			return nodes.filter((n) => n.totalSecs > 0).sort((a, b) => b.totalSecs - a.totalSecs || byName(a, b));
	}
}

/** How many nodes each sort lists, for the tab counts. */
export function sortCounts(nodes: NodeInsight[]): Record<InsightSort, number> {
	return {
		slower: sortInsights(nodes, 'slower').length,
		flaky: sortInsights(nodes, 'flaky').length,
		failing: sortInsights(nodes, 'failing').length,
		expensive: sortInsights(nodes, 'expensive').length
	};
}

/** "1.2 GB", "340 kB" */
export function formatBytes(n: number | null | undefined): string | null {
	if (n == null) return null;
	const units = ['B', 'kB', 'MB', 'GB', 'TB'];
	let v = n;
	let i = 0;
	while (v >= 1000 && i < units.length - 1) {
		v /= 1000;
		i++;
	}
	return `${i === 0 ? v : v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

/** "12,345" */
export const formatCount = (n: number | null | undefined) => (n == null ? null : n.toLocaleString('en-US'));
