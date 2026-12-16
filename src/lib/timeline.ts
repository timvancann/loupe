// Run timeline: bars packed into lanes by overlap, offsets in seconds from the run's first start.
// dbt's thread_id is useless for grouping: dbt v2 starts a fresh "Thread-N" per node, so a run
// of 1800 nodes had hundreds of them. Packing gives as many lanes as the peak concurrency.
// The critical path itself is computed by the backend (plan ruling 13); here we only mark it.

import type { NodeResult } from './api';

export interface Bar {
	uniqueId: string;
	name: string;
	status: string;
	start: number;
	end: number;
	critical: boolean;
	/** Still going: its end is "now". */
	running: boolean;
}

export interface LaneRow {
	/** 1-based */
	lane: number;
	bars: Bar[];
}

export interface TimelineModel {
	rows: LaneRow[];
	/** seconds from first start to last end */
	span: number;
	/** ms timestamp of the first start; null without timed bars */
	t0: number | null;
}

export interface TimelineOptions {
	/** ms timestamp: running nodes (started, not finished) end here. Without it they are left out. */
	now?: number;
	/** One row per node, by start time, instead of packed lanes. */
	perNode?: boolean;
}

export function buildTimeline(results: NodeResult[], criticalPath: string[], opts: TimelineOptions = {}): TimelineModel {
	const crit = new Set(criticalPath);
	const isRunning = (r: NodeResult) => !r.completedAt && r.status === 'running' && opts.now != null;
	const timed = results.filter((r) => r.startedAt && (r.completedAt || isRunning(r)));
	if (!timed.length) return { rows: [], span: 0, t0: null };
	const t0 = Math.min(...timed.map((r) => Date.parse(r.startedAt!)));
	const bars: Bar[] = timed.map((r) => {
		const running = !r.completedAt;
		const start = (Date.parse(r.startedAt!) - t0) / 1000;
		const endMs = running ? opts.now! : Date.parse(r.completedAt!);
		// a skipped node never ran: whatever dbt stamped, it is a point in time
		const end = r.status === 'skipped' ? start : Math.max(start, (endMs - t0) / 1000);
		return { uniqueId: r.uniqueId, name: r.name, status: r.status, start, end, critical: crit.has(r.uniqueId), running };
	});
	bars.sort((x, y) => x.start - y.start || x.end - y.end || x.name.localeCompare(y.name));
	const span = Math.max(...bars.map((b) => b.end), opts.now != null ? (opts.now - t0) / 1000 : 0);
	if (opts.perNode) return { rows: bars.map((b, i) => ({ lane: i + 1, bars: [b] })), span, t0 };
	// Greedy: each bar goes in the first lane that is free by its start.
	const rows: LaneRow[] = [];
	const freeAt: number[] = [];
	for (const b of bars) {
		const i = freeAt.findIndex((t) => t <= b.start);
		if (i < 0) {
			rows.push({ lane: rows.length + 1, bars: [b] });
			freeAt.push(b.end);
		} else {
			rows[i].bars.push(b);
			freeAt[i] = b.end;
		}
	}
	return { rows, span, t0 };
}

/** Axis ticks at a "nice" step (1, 2, 5 x 10^n seconds) so roughly `target` ticks fit. */
export function ticks(span: number, target = 6): number[] {
	if (span <= 0) return [0];
	const raw = span / target;
	const pow = 10 ** Math.floor(Math.log10(raw));
	const step = [1, 2, 5, 10].map((m) => m * pow).find((s) => s >= raw) ?? 10 * pow;
	const out: number[] = [];
	for (let t = 0; t <= span + 1e-9; t += step) out.push(Math.round(t * 1000) / 1000);
	return out;
}

/** Execution time delta vs a previous run, per node; null when the node wasn't in it. */
export function deltas(current: NodeResult[], previous: NodeResult[]): Map<string, number> {
	const prev = new Map(previous.map((r) => [r.uniqueId, r.executionTime]));
	const out = new Map<string, number>();
	for (const r of current) {
		const p = prev.get(r.uniqueId);
		if (p != null && r.executionTime != null) out.set(r.uniqueId, r.executionTime - p);
	}
	return out;
}

/** Approximate width of one character of the bar label (12px IBM Plex Sans). */
export const LABEL_CHAR_PX = 6.6;

/** The label a bar `widthPx` wide can hold: the whole name, the name cut with an ellipsis, or
 * null when not even `minChars` characters fit. `reserve` is room for padding and a glyph. */
export function fitLabel(name: string, widthPx: number, reserve = 8, minChars = 3, charPx = LABEL_CHAR_PX): string | null {
	const room = Math.floor((widthPx - reserve) / charPx + 1e-9);
	if (room >= name.length) return name;
	if (room - 1 < minChars) return null;
	return `${name.slice(0, room - 1)}…`;
}
