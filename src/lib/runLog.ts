// The run page's Log tab (ruling 13) and Compare tab: filtering parsed log lines, and two runs'
// results side by side.

import type { LogLine, NodeResult } from './api';
import { FAILED } from './runs';

export type LevelFilter = 'all' | 'warn' | 'error';

export interface LogFilter {
	/** a level shows that level only, as its count says */
	level: LevelFilter;
	node: string | null;
	query: string;
}

/** The lines a filter keeps, in order. The query matches message, code, event and node, any case. */
export function filterLog(lines: LogLine[], f: LogFilter): LogLine[] {
	const q = f.query.trim().toLowerCase();
	return lines.filter(
		(l) =>
			(f.level === 'all' || l.level === f.level) &&
			(!f.node || l.uniqueId === f.node) &&
			(!q || [l.message, l.code, l.event, l.uniqueId].some((s) => s?.toLowerCase().includes(q)))
	);
}

/** Lines per level, for the filter's counts. */
export function levelCounts(lines: LogLine[]): Record<'info' | 'warn' | 'error', number> {
	const c = { info: 0, warn: 0, error: 0 };
	for (const l of lines) c[l.level in c ? l.level : 'info']++;
	return c;
}

/** "11:07:41" in local time, as the run header shows times; empty without a valid time. */
export function logTime(ts: string | null): string {
	const d = ts ? new Date(ts) : null;
	return d && !Number.isNaN(d.getTime()) ? d.toTimeString().slice(0, 8) : '';
}

/** A text cut around every case-insensitive match of `query`, for highlighting search hits. */
export function splitHits(text: string, query: string): { text: string; hit: boolean }[] {
	const q = query.trim().toLowerCase();
	if (!q) return [{ text, hit: false }];
	const out: { text: string; hit: boolean }[] = [];
	const low = text.toLowerCase();
	let at = 0;
	for (let i = low.indexOf(q); i >= 0; i = low.indexOf(q, i + q.length)) {
		if (i > at) out.push({ text: text.slice(at, i), hit: false });
		out.push({ text: text.slice(i, i + q.length), hit: true });
		at = i + q.length;
	}
	if (at < text.length) out.push({ text: text.slice(at), hit: false });
	return out;
}

// ---- Compare with another run ----

/** failsHere / failsThere: failed in one run, passed (or warned) in the other. changed: any
 * other status difference (warn, skipped, cancelled against a pass, ...). */
export type CompareFlag = 'failsHere' | 'failsThere' | 'changed' | null;

export interface CompareRow {
	uniqueId: string;
	name: string;
	resourceType: string;
	here: NodeResult | null;
	there: NodeResult | null;
	flag: CompareFlag;
	/** here / there - 1, when both ran (not failed or skipped) and took time */
	change: number | null;
}

const failed = (r: NodeResult | null) => !!r && FAILED.includes(r.status);
const passed = (r: NodeResult | null) => !!r && ['success', 'pass', 'warn'].includes(r.status);
/** success and pass are the same outcome for different resource types */
const same = (a: string, b: string) => a === b || (['success', 'pass'].includes(a) && ['success', 'pass'].includes(b));
const timed = (r: NodeResult | null) => !!r && !failed(r) && !['skipped', 'cancelled'].includes(r.status);

/** "fails here, passes there", "warn here, success there" */
export function flagText(r: CompareRow): string | null {
	if (r.flag === 'failsHere') return 'fails here, passes there';
	if (r.flag === 'failsThere') return 'passes here, fails there';
	if (r.flag === 'changed') return `${r.here!.status} here, ${r.there!.status} there`;
	return null;
}

/** "27% slower", "40% faster"; empty under 10% (ruling 21) or without a change. */
export function changeText(c: number | null, noise = 0.1): string {
	if (c == null || Math.abs(c) < noise) return '';
	return `${Math.round(Math.abs(c) * 100)}% ${c > 0 ? 'slower' : 'faster'}`;
}

/** One row per node in either run: status changes first (failing here, failing there, then
 * other changes), then nodes in both runs, then the rest, each by name. */
export function compareRuns(here: NodeResult[], there: NodeResult[]): CompareRow[] {
	const a = new Map(here.map((r) => [r.uniqueId, r]));
	const b = new Map(there.map((r) => [r.uniqueId, r]));
	const ids = [...new Set([...a.keys(), ...b.keys()])];
	const rows = ids.map((id): CompareRow => {
		const h = a.get(id) ?? null;
		const t = b.get(id) ?? null;
		const flag: CompareFlag =
			failed(h) && passed(t) ? 'failsHere' : failed(t) && passed(h) ? 'failsThere' : h && t && !same(h.status, t.status) ? 'changed' : null;
		const ht = h?.executionTime;
		const tt = t?.executionTime;
		const any = (h ?? t)!;
		return {
			uniqueId: id,
			name: any.name,
			resourceType: any.resourceType,
			here: h,
			there: t,
			flag,
			change: ht != null && tt != null && tt > 0 && timed(h) && timed(t) ? ht / tt - 1 : null
		};
	});
	const rank = (r: CompareRow) => (r.flag === 'failsHere' ? 0 : r.flag === 'failsThere' ? 1 : r.flag === 'changed' ? 2 : r.here && r.there ? 3 : 4);
	return rows.sort((x, y) => rank(x) - rank(y) || x.name.localeCompare(y.name));
}
