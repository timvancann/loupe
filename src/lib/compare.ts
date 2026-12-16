// Pure logic behind Compare with prod on the Changes page (compare spec D1 to D8, §3, ruling 27):
// when it is offered, the one-line summary of a result, the detail rows and the footer.

import type { ChangeBaseKind, DiffColumn, DiffNode, DiffResult, DiffResults, DrillWhat, KeySource, StoredDiff } from './api';
import { formatAge } from './format';

/** "Compare all built with prod" asks for a second click above this many models. */
export const COMPARE_CONFIRM_ABOVE = 10;

/** The guard reason for an adapter Compare doesn't support; said once for the page, not per row. */
export const UNSUPPORTED = 'Snowflake and DuckDB only';

/** Offered on the Production and My dev bases, when a production manifest is set (D2). */
export const compareOffered = (base: ChangeBaseKind, d: DiffResults | null) => (base === 'production' || base === 'myDev') && !!d?.prodConfigured;

/** On Production or My dev without a production manifest: the toolbar says what's missing. */
export const compareNeedsProd = (base: ChangeBaseKind, d: DiffResults | null) => (base === 'production' || base === 'myDev') && !!d && !d.prodConfigured;

/** Every model is blocked because the adapter is unsupported: the detail to show once. */
export function unsupportedNote(d: DiffResults | null): string | null {
	const nodes = d?.nodes ?? [];
	if (!nodes.length || !nodes.every((n) => n.blocked === UNSUPPORTED)) return null;
	return nodes[0].blockedDetail ?? UNSUPPORTED;
}

/** The models "Compare all built with prod" starts: not blocked by a guard, not already running. */
export const comparable = (d: DiffResults | null) => (d?.nodes ?? []).filter((n) => !n.blocked && n.phase === 'idle');

/** Any compare queued or running: the page polls until none is. */
export const comparing = (d: DiffResults | null) => (d?.nodes ?? []).some((n) => n.phase !== 'idle');

const num = (n: number) => n.toLocaleString('en-US');
const signed = (n: number) => (n > 0 ? `+${num(n)}` : n < 0 ? `-${num(-n)}` : '0');

/** Said for a model whose prod table information_schema doesn't show. */
export const NOT_FOUND_IN_PROD = 'not found in prod (missing, or not visible to your role)';

/** "1,204,331 to 1,204,355 rows (+24)", "1,204 rows, no change", or the dev count alone. */
export function rowsText(r: DiffResult): string {
	if (!r.inProd || r.prodRows == null) return `${num(r.devRows)} rows in dev, ${NOT_FOUND_IN_PROD}`;
	if (r.prodRows === r.devRows) return `${num(r.devRows)} rows, no change`;
	return `${num(r.prodRows)} to ${num(r.devRows)} rows (${signed(r.devRows - r.prodRows)})`;
}

/** "cols +1 -0, 1 retyped"; null when not in prod. */
export function colsText(r: DiffResult): string | null {
	if (!r.inProd) return null;
	const base = `cols +${r.columnsAdded.length} -${r.columnsRemoved.length}`;
	return r.columnsRetyped.length ? `${base}, ${r.columnsRetyped.length} retyped` : base;
}

/** A count in the sample scaled to the whole table. */
const about = (n: number, pct: number) => num(Math.round((n * 100) / pct));

/** "added 24, removed 0, changed 3,112"; sampled, the counts are the sample's, with an estimate
 * for the whole table (ruling 27). Null when rows were not matched by key. */
export function keyedText(r: DiffResult): string | null {
	if (!r.inProd || r.added == null || r.removed == null || r.changed == null) return null;
	const counts = `added ${num(r.added)}, removed ${num(r.removed)}, changed ${num(r.changed)}`;
	const pct = r.samplePct;
	if (!pct) return counts;
	return `${counts} in a ${pct}% sample (about ${about(r.added, pct)}, ${about(r.removed, pct)} and ${about(r.changed, pct)})`;
}

/** What "changed" means, for the summary's tooltip. */
export const CHANGED_TITLE =
	'added: keys only in dev. removed: keys only in prod. changed: keys in both where at least one shared column differs (NULL equals NULL; retyped and ignored columns are not compared).';

/** Why the keyed counts are missing although a key was inferred. */
export function unmatchedText(r: DiffResult): string | null {
	if (!r.inProd || r.added != null) return null;
	if ((r.devDuplicateKeys ?? 0) + (r.prodDuplicateKeys ?? 0) > 0) return 'duplicate keys, rows not matched';
	return 'no key';
}

/** "2 dev rows and 1 prod row have a NULL key ..."; null when there are none. */
export function nullKeysText(r: DiffResult): string | null {
	const dev = r.devNullKeys ?? 0;
	const prod = r.prodNullKeys ?? 0;
	if (!dev && !prod) return null;
	const rows = (n: number, side: string) => `${num(n)} ${side} ${n === 1 ? 'row' : 'rows'}`;
	return `${rows(dev, 'dev')} and ${rows(prod, 'prod')} have a NULL key; they are left out of the matching.`;
}

/** "ignoring LOADED_AT" for the summary; null when nothing was ignored. */
export const ignoredText = (r: DiffResult) => (r.ignored.length ? `ignoring ${r.ignored.join(', ')}` : null);

/** The node's ignore list differs from what its stored compare used: applies next time. */
export function ignorePending(n: DiffNode): boolean {
	const used = n.result?.result.ignored ?? [];
	const want = n.ignored;
	return used.length !== want.length || want.some((c) => !used.includes(c));
}

/** "stale: rebuilt 25 min ago", "stale: file edited since"; null while current. */
export function staleText(s: StoredDiff, now = Date.now()): string | null {
	if (!s.stale) return null;
	if (s.rebuiltAt) return `stale: rebuilt ${formatAge(s.rebuiltAt, now)}`;
	if (/edited/i.test(s.stale)) return 'stale: file edited since';
	return 'stale';
}

const SOURCE: Record<KeySource, string> = {
	primaryKey: 'primary_key constraint',
	uniqueKey: 'unique_key config',
	tests: 'unique and not_null tests',
	snapshotId: "the snapshot's dbt_scd_id"
};

/** "key order_id (unique_key config)", or why there is none. */
export function keyText(key: string[], source: KeySource | null): string {
	if (!key.length) return 'no key: counts, schema, nulls and distinct values only';
	return `key ${key.join(', ')}${source ? ` (${SOURCE[source]})` : ''}`;
}

/** What to add for a key, shown with a keyless compare. */
export const NO_KEY_HINT = 'Add a primary_key constraint, a unique_key config, or unique and not_null tests on one column to match rows.';

/** The Compare with prod button's tooltip: the key the compare will use. */
export function compareTitle(n: DiffNode): string {
	if (!n.key.length) return `Compare dev with prod. No key found, so it compares counts, schema, nulls and distinct values. ${NO_KEY_HINT}`;
	return `Compare dev with prod, matching rows on ${n.key.join(', ')}${n.keySource ? ` (${SOURCE[n.keySource]})` : ''}`;
}

/** Mismatches as a share of matched rows: "0.2%", "<0.1%" when tiny but not zero. */
export function mismatchPct(mismatches: number | null, matched: number | null): string {
	if (mismatches == null || !matched) return '';
	if (mismatches === 0) return '0%';
	const p = (mismatches / matched) * 100;
	if (p < 0.1) return '<0.1%';
	return `${p < 10 ? p.toFixed(1) : Math.round(p)}%`;
}

/** A keyless column's "nulls 1 to 3, distinct 8 to 9" ("~" when approximate). */
export function profileText(c: DiffColumn, approx: boolean): string {
	const pair = (a: number | null, b: number | null) => (a === b ? num(a ?? 0) : `${num(b ?? 0)} to ${num(a ?? 0)}`);
	const d = approx ? '~' : '';
	return `nulls ${pair(c.devNulls, c.prodNulls)}, distinct ${d}${pair(c.devDistinct, c.prodDistinct)}`;
}

/** The panel footer: sample rate, prod manifest time and the dev build the compare read (§3). */
export function footerText(s: StoredDiff, prodManifestAt: string | null, now = Date.now()): string {
	const r = s.result;
	const parts = [r.samplePct ? `${r.samplePct}% of keys sampled on both sides` : r.approxDistinct ? 'distinct counts approximate' : 'every row read'];
	const prodAt = s.prodGeneratedAt ?? prodManifestAt;
	if (prodAt) parts.push(`prod manifest from ${formatAge(prodAt, now)}`);
	if (s.devRunId != null) parts.push(`dev from run #${s.devRunId}${r.devBuiltAt ? `, built ${formatAge(r.devBuiltAt, now)}` : ''}`);
	else if (r.devBuiltAt) parts.push(`dev built ${formatAge(r.devBuiltAt, now)}`);
	parts.push(`compared ${formatAge(s.ranAt, now)}`);
	return parts.join(', ');
}

/** Schema changes as short lines: "added extra (INTEGER)", "retyped amount NUMBER(38,0) to NUMBER(38,2)". */
export function schemaLines(r: DiffResult): string[] {
	const out: string[] = [];
	if (r.columnsAdded.length) out.push(`added ${r.columnsAdded.map((c) => `${c.name} (${c.dataType})`).join(', ')}`);
	if (r.columnsRemoved.length) out.push(`removed ${r.columnsRemoved.map((c) => `${c.name} (${c.dataType})`).join(', ')}`);
	for (const t of r.columnsRetyped) out.push(`retyped ${t.name} ${t.prodType} to ${t.devType}`);
	return out;
}

/** What the Changes list needs to show Compare: the nodes, which panels are open, the actions. */
export interface CompareView {
	nodes: ReadonlyMap<string, DiffNode>;
	open: ReadonlySet<string>;
	prodManifestAt: string | null;
	ontoggle: (uid: string) => void;
	oncompare: (uid: string) => void;
	oncancel: (uid: string) => void;
	ondrill: (uid: string, what: DrillWhat) => void;
	onignore: (uid: string, column: string, ignore: boolean) => void;
}

/** The rows under a compared model, all one row high so the list stays windowed. */
export type CompareRow =
	| { kind: 'cmpSummary'; node: DiffNode; open: boolean; expandable: boolean }
	| { kind: 'cmpLine'; uid: string; text: string; muted: boolean }
	| { kind: 'cmpKeys'; uid: string; result: DiffResult }
	| { kind: 'cmpHead'; uid: string; keyed: boolean; sampled: boolean }
	| { kind: 'cmpCol'; uid: string; column: DiffColumn; result: DiffResult }
	| { kind: 'cmpIgnored'; uid: string; column: string; now: boolean; pending: boolean }
	| { kind: 'cmpFoot'; uid: string; stored: StoredDiff };

/** The summary line when there is something to say (a result, a failure, a cancel), then the
 * panel's rows when it is open: schema changes, the key, the columns, the footer. A model not
 * found in prod has nothing to expand. */
export function compareRows(n: DiffNode | undefined, open: boolean): CompareRow[] {
	if (!n || (!n.result && !n.error && !n.cancelled)) return [];
	const s = n.result;
	const expandable = !!s && s.result.inProd && !n.error;
	const out: CompareRow[] = [{ kind: 'cmpSummary', node: n, open: open && expandable, expandable }];
	if (!open || !expandable || !s) return out;
	const r = s.result;
	const uid = n.uniqueId;
	for (const text of schemaLines(r)) out.push({ kind: 'cmpLine', uid, text, muted: false });
	out.push({ kind: 'cmpLine', uid, text: keyText(r.key, r.keySource), muted: true });
	if (r.keyNote) out.push({ kind: 'cmpLine', uid, text: r.keyNote, muted: true });
	const nulls = nullKeysText(r);
	if (nulls) out.push({ kind: 'cmpLine', uid, text: nulls, muted: true });
	if ((r.added ?? 0) + (r.removed ?? 0) > 0) out.push({ kind: 'cmpKeys', uid, result: r });
	if (r.columns.length) {
		out.push({ kind: 'cmpHead', uid, keyed: r.key.length > 0, sampled: !!r.samplePct });
		for (const column of r.columns) out.push({ kind: 'cmpCol', uid, column, result: r });
	}
	// ignored now, or by this compare: each with its way back
	for (const column of [...new Set([...r.ignored, ...n.ignored])]) {
		const now = n.ignored.includes(column);
		out.push({ kind: 'cmpIgnored', uid, column, now, pending: r.ignored.includes(column) !== now });
	}
	out.push({ kind: 'cmpFoot', uid, stored: s });
	return out;
}
