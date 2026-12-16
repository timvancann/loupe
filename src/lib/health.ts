// Pure logic behind the Health page (changes spec §3): the status lines, drift grouping and
// filters, freshness limits, and the model page's health chips.

import type { DriftKind, DriftRow, FreshnessHistory, FreshnessRow, HealthResult, HealthState } from './api';

export type Section = 'connection' | 'freshness' | 'drift';
export const SECTIONS: { id: Section; label: string }[] = [
	{ id: 'connection', label: 'Connection' },
	{ id: 'freshness', label: 'Freshness' },
	{ id: 'drift', label: 'Drift' }
];

/** Worst first; undocumented is off unless picked. */
export const DRIFT_KINDS: { kind: DriftKind; label: string }[] = [
	{ kind: 'missingInWarehouse', label: 'not in warehouse' },
	{ kind: 'typeDiffers', label: 'type differs' },
	{ kind: 'notBuilt', label: 'not built yet' },
	{ kind: 'undocumented', label: 'not documented' }
];
const KIND_ORDER = DRIFT_KINDS.map((k) => k.kind);
export const driftLabel = (k: DriftKind) => DRIFT_KINDS.find((d) => d.kind === k)!.label;

/** An age in formatAge's units: "45 min", "26h", "3d". */
export function formatSecs(secs: number | null | undefined): string {
	if (secs == null || !Number.isFinite(secs)) return '';
	if (secs < 3600) return `${Math.max(1, Math.round(secs / 60))} min`;
	if (secs < 2 * 86400) return `${Math.round(secs / 3600)}h`;
	return `${Math.round(secs / 86400)}d`;
}

/** A configured limit, exact, in the shared span format: 50h stays "50h", 48h is "2d". */
export function formatLimit(secs: number): string {
	if (secs >= 2 * 86400 && secs % 86400 === 0) return `${secs / 86400}d`;
	if (secs >= 3600 && secs % 3600 === 0) return `${secs / 3600}h`;
	return `${Math.max(1, Math.round(secs / 60))} min`;
}

export interface StatusLine {
	section: Section;
	/** a StatusGlyph word: 'never' for a check not run yet, 'none' (no glyph) when not configured */
	glyph: string;
	text: string;
	/** ISO time the result is from, for "ran 4 min ago" */
	ranAt: string | null;
}

const glyphOf = (r: HealthResult<unknown> | null) => (!r || r.status === 'none' ? 'never' : r.status);

/** The Freshness line for a synced source (Wave 6): its tables' latest checks, worst first,
 * e.g. "prod: 1 error, 1 pass". Null for local or a source without checks. */
export function freshnessLineFrom(history: FreshnessHistory | null, source: string): StatusLine | null {
	if (!history || source === 'local') return null;
	const latest = history.tables.filter((t) => t.source === source && t.points.length).map((t) => t.points.at(-1)!);
	if (!latest.length) return null;
	const order = ['runtime error', 'error', 'warn', 'pass'];
	const counts = new Map<string, number>();
	for (const p of latest) counts.set(p.status, (counts.get(p.status) ?? 0) + 1);
	const rank = (s: string) => (order.includes(s) ? order.indexOf(s) : order.length);
	const statuses = [...counts.keys()].sort((a, b) => rank(a) - rank(b));
	const ranAt = latest.map((p) => p.checkedAt).sort().at(-1)!;
	// A late source is stale, as in the tree and the rows below; only a failed check is an error.
	const word = (s: string) => (s === 'warn' || s === 'error' ? `stale (${s})` : s);
	return {
		section: 'freshness',
		glyph: statuses[0] === 'warn' || statuses[0] === 'error' ? 'stale' : statuses[0],
		text: `${source}: ${statuses.map((s) => `${counts.get(s)} ${word(s)}`).join(', ')}`,
		ranAt
	};
}

/** One line per check (spec §3.1); a check never run reads "not run". `freshness` replaces
 * the Freshness line, for the source the Freshness section shows. */
export function statusLines(h: HealthState, freshnessOverride: StatusLine | null = null): StatusLine[] {
	const freshness: StatusLine =
		freshnessOverride ??
		(h.freshnessConfigured === 0
			? { section: 'freshness', glyph: 'none', text: `not configured on any of ${h.sourceCount} sources`, ranAt: null }
			: { section: 'freshness', glyph: glyphOf(h.freshness), text: h.freshness?.summary ?? 'not run', ranAt: h.freshness?.ranAt ?? null });
	return [
		{ section: 'connection', glyph: glyphOf(h.connection), text: h.connection?.summary ?? 'not run', ranAt: h.connection?.ranAt ?? null },
		freshness,
		{ section: 'drift', glyph: glyphOf(h.drift), text: h.drift?.summary ?? 'not run', ranAt: h.drift?.payload.catalogAt ?? h.drift?.ranAt ?? null }
	];
}

/** Which section a running check belongs to: the catalog refresh is Drift's. */
export const sectionOf = (kind: string): Section => (kind === 'catalog' ? 'drift' : (kind as Section));

/** "models/marts/fct_orders.sql" -> "models/marts" */
export const folderOf = (path: string | null) => (path && path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '');

export function driftFolders(rows: DriftRow[]): string[] {
	return [...new Set(rows.map((r) => folderOf(r.path)).filter(Boolean))].sort();
}

/** No kind picked: everything but undocumented. A folder keeps that folder and below. */
export function filterDrift(rows: DriftRow[], kind: DriftKind | null, folder: string | null): DriftRow[] {
	return rows.filter(
		(r) =>
			(kind ? r.kind === kind : r.kind !== 'undocumented') &&
			(!folder || folderOf(r.path) === folder || folderOf(r.path).startsWith(`${folder}/`))
	);
}

export function driftCounts(rows: DriftRow[]): Record<DriftKind, number> {
	const out = { missingInWarehouse: 0, typeDiffers: 0, notBuilt: 0, undocumented: 0 };
	for (const r of rows) out[r.kind]++;
	return out;
}

export interface DriftGroup {
	uniqueId: string;
	name: string;
	path: string | null;
	rows: DriftRow[];
}

/** Grouped by model; models with the worst kind first, then by name. Rows by kind, then column. */
export function groupDrift(rows: DriftRow[]): DriftGroup[] {
	const by = new Map<string, DriftGroup>();
	for (const r of rows) {
		const g = by.get(r.uniqueId) ?? { uniqueId: r.uniqueId, name: r.name, path: r.path, rows: [] };
		g.rows.push(r);
		by.set(r.uniqueId, g);
	}
	const rank = (r: DriftRow) => KIND_ORDER.indexOf(r.kind);
	const groups = [...by.values()];
	for (const g of groups) g.rows.sort((a, b) => rank(a) - rank(b) || (a.column ?? '').localeCompare(b.column ?? ''));
	return groups.sort((a, b) => rank(a.rows[0]) - rank(b.rows[0]) || a.name.localeCompare(b.name));
}

/** "26 h old, warn after 24 h, error after 48 h" */
export function freshnessLimits(r: FreshnessRow): string {
	const parts: string[] = [];
	if (r.ageSecs != null) parts.push(`${formatSecs(r.ageSecs)} old`);
	if (r.warnAfter != null) parts.push(`warn after ${formatLimit(r.warnAfter)}`);
	if (r.errorAfter != null) parts.push(`error after ${formatLimit(r.errorAfter)}`);
	return parts.join(', ');
}

export const FRESHNESS_SNIPPET = `sources:
  - name: raw
    loaded_at_field: _loaded_at
    config:
      freshness:
        warn_after: {count: 12, period: hour}
        error_after: {count: 24, period: hour}`;

export interface HealthChip {
	text: string;
	glyph: 'error' | 'warn';
	section: Section;
}

/**
 * Model page chips, only for real breakage (spec §3.5): documented columns missing in the
 * warehouse, a declared type that differs, and freshness warn or error.
 */
export function healthChips(h: HealthState | null, uniqueId: string): HealthChip[] {
	if (!h) return [];
	const out: HealthChip[] = [];
	const drift = h.drift?.payload.rows.filter((r) => r.uniqueId === uniqueId) ?? [];
	const missing = drift.filter((r) => r.kind === 'missingInWarehouse').length;
	const differs = drift.filter((r) => r.kind === 'typeDiffers').length;
	const cols = (n: number) => `${n} ${n === 1 ? 'column' : 'columns'}`;
	// warn, as on the Health page: drift is a mismatch to look at, not a failed run
	if (missing) out.push({ text: `${cols(missing)} missing in warehouse`, glyph: 'warn', section: 'drift' });
	if (differs) out.push({ text: `${cols(differs)} with a different type`, glyph: 'warn', section: 'drift' });
	const f = h.freshness?.payload.rows.find((r) => r.uniqueId === uniqueId);
	if (f && (f.status === 'warn' || f.status === 'error'))
		out.push({ text: `freshness ${f.status}${f.ageSecs != null ? ` ${formatSecs(f.ageSecs)}` : ''}`, glyph: f.status, section: 'freshness' });
	return out;
}
