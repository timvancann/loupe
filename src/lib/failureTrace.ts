import type { Lineage, NodeHistoryEntry, RunSummary } from './api';
import { FAILED } from './runs';

// Store one predecessor per node. Materialize a shortest path only for displayed results.
export function tracePaths(start: string, edges: Lineage['edges']) {
	function walk(reverse: boolean) {
		const next = new Map<string, string[]>();
		for (const [p, c] of edges) {
			const [from, to] = reverse ? [c, p] : [p, c];
			if (!next.has(from)) next.set(from, []);
			next.get(from)!.push(to);
		}
		const via = new Map<string, string>();
		const queue = [start];
		for (const id of queue) {
			for (const child of next.get(id) ?? []) {
				if (child === start || via.has(child)) continue;
				via.set(child, id);
				queue.push(child);
			}
		}
		return {
			has: (id: string) => via.has(id),
			get(id: string) {
				if (!via.has(id)) return null;
				const path = [id];
				while (id !== start) {
					id = via.get(id)!;
					path.push(id);
				}
				return reverse ? path : path.reverse();
			}
		};
	}
	return { up: walk(true), down: walk(false) };
}

type Outcome = Pick<NodeHistoryEntry, 'runId' | 'source' | 'status' | 'completedAt' | 'runStartedAt'>;

export function priorOutcomes(history: Outcome[], run: Pick<RunSummary, 'id' | 'source' | 'startedAt'>) {
	const cutoff = Date.parse(run.startedAt ?? '');
	if (!Number.isFinite(cutoff)) return null;
	const time = (r: Outcome) => Date.parse(r.completedAt ?? r.runStartedAt ?? '');
	const passed = (r: Outcome) => r.status === 'pass' || r.status === 'success';
	const before = history
		.filter((r) => r.runId !== run.id && r.source === run.source && time(r) < cutoff && (passed(r) || FAILED.includes(r.status)))
		.sort((a, b) => time(b) - time(a));
	const recent = before.slice(0, 10);
	return { total: recent.length, failed: recent.filter((r) => !passed(r)).length, lastSuccess: before.find(passed)?.runId };
}
