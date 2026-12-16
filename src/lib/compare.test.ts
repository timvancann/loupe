import { describe, expect, it } from 'vitest';
import type { DiffColumn, DiffNode, DiffResult, StoredDiff } from './api';
import {
	colsText,
	comparable,
	compareNeedsProd,
	compareOffered,
	compareRows,
	compareTitle,
	comparing,
	footerText,
	ignoredText,
	ignorePending,
	keyedText,
	keyText,
	mismatchPct,
	nullKeysText,
	profileText,
	rowsText,
	schemaLines,
	staleText,
	unmatchedText,
	unsupportedNote,
	UNSUPPORTED
} from './compare';

const col = (name: string, mismatches: number | null): DiffColumn => ({ name, prodName: name, mismatches, devNulls: null, prodNulls: null, devDistinct: null, prodDistinct: null });
const result = (over: Partial<DiffResult> = {}): DiffResult => ({
	dialect: 'snowflake',
	devRelation: 'DB.DEV.T',
	prodRelation: 'DB.PROD.T',
	inProd: true,
	devRows: 1204355,
	prodRows: 1204331,
	key: ['ORDER_ID'],
	keyProd: ['ORDER_ID'],
	keySource: 'uniqueKey',
	keyNote: null,
	samplePct: null,
	devNullKeys: 0,
	prodNullKeys: 0,
	devDuplicateKeys: 0,
	prodDuplicateKeys: 0,
	ignored: [],
	approxDistinct: false,
	columnsAdded: [{ name: 'EXTRA', dataType: 'NUMBER(38,0)' }],
	columnsRemoved: [],
	columnsRetyped: [{ name: 'AMOUNT', devType: 'NUMBER(38,2)', prodType: 'NUMBER(38,0)' }],
	added: 24,
	removed: 0,
	changed: 3112,
	matched: 1204331,
	columns: [col('STATUS', 3112), col('AMOUNT', null)],
	devBuiltAt: '2026-12-13T11:55:00Z',
	...over
});
const stored = (r: DiffResult, over: Partial<StoredDiff> = {}): StoredDiff => ({
	ranAt: '2026-12-13T11:58:00Z',
	devRunId: 12,
	prodGeneratedAt: '2026-12-13T10:00:00Z',
	stale: null,
	rebuiltAt: null,
	result: r,
	...over
});
const node = (over: Partial<DiffNode> = {}): DiffNode => ({
	uniqueId: 'model.p.t',
	blocked: null,
	blockedDetail: null,
	key: ['order_id'],
	keySource: 'uniqueKey',
	ignored: [],
	phase: 'idle',
	error: null,
	cancelled: false,
	result: null,
	...over
});
const NOW = Date.parse('2026-12-13T12:00:00Z');

describe('compare: the summary line (spec §3, ruling 27)', () => {
	it('rows, columns and keyed counts', () => {
		const r = result();
		expect(rowsText(r)).toBe('1,204,331 to 1,204,355 rows (+24)');
		expect(colsText(r)).toBe('cols +1 -0, 1 retyped');
		expect(keyedText(r)).toBe('added 24, removed 0, changed 3,112');
	});
	it('fewer rows, no change, no retyped columns', () => {
		expect(rowsText(result({ devRows: 90, prodRows: 100 }))).toBe('100 to 90 rows (-10)');
		expect(rowsText(result({ devRows: 1204, prodRows: 1204 }))).toBe('1,204 rows, no change');
		expect(colsText(result({ columnsAdded: [], columnsRetyped: [] }))).toBe('cols +0 -0');
	});
	it('sampled counts say so, with an estimate for the whole table', () => {
		const r = result({ samplePct: 10, added: 12, removed: 2, changed: 182 });
		expect(keyedText(r)).toBe('added 12, removed 2, changed 182 in a 10% sample (about 120, 20 and 1,820)');
	});
	it('a model not found in prod: its dev rows, and why it may be missing', () => {
		const r = result({ inProd: false, prodRows: null, devRows: 12 });
		expect(rowsText(r)).toBe('12 rows in dev, not found in prod (missing, or not visible to your role)');
		expect(colsText(r)).toBeNull();
		expect(keyedText(r)).toBeNull();
	});
	it('without matched keys, says why', () => {
		const none = { key: [], added: null, removed: null, changed: null };
		expect(keyedText(result(none))).toBeNull();
		expect(unmatchedText(result(none))).toBe('no key');
		expect(unmatchedText(result({ ...none, devDuplicateKeys: 3 }))).toBe('duplicate keys, rows not matched');
		expect(unmatchedText(result())).toBeNull();
	});
	it('ignored columns are named; a pending change is noticed', () => {
		expect(ignoredText(result({ ignored: ['LOADED_AT'] }))).toBe('ignoring LOADED_AT');
		expect(ignoredText(result())).toBeNull();
		const s = stored(result({ ignored: ['LOADED_AT'] }));
		expect(ignorePending(node({ ignored: ['LOADED_AT'], result: s }))).toBe(false);
		expect(ignorePending(node({ ignored: [], result: s }))).toBe(true);
	});
	it('stale says why', () => {
		expect(staleText(stored(result()), NOW)).toBeNull();
		expect(staleText(stored(result(), { stale: 'Rebuilt since this compare', rebuiltAt: '2026-12-13T11:35:00Z' }), NOW)).toBe('stale: rebuilt 25 min ago');
		expect(staleText(stored(result(), { stale: 'Edited since this compare' }), NOW)).toBe('stale: file edited since');
	});
});

describe('compare: the panel', () => {
	it('mismatch percentages over matched keys', () => {
		expect(mismatchPct(3112, 1204331)).toBe('0.3%');
		expect(mismatchPct(0, 100)).toBe('0%');
		expect(mismatchPct(1, 100000)).toBe('<0.1%');
		expect(mismatchPct(50, 100)).toBe('50%');
		expect(mismatchPct(null, 100)).toBe('');
		expect(mismatchPct(1, 0)).toBe('');
	});
	it('NULL keys are counted apart', () => {
		expect(nullKeysText(result())).toBeNull();
		expect(nullKeysText(result({ devNullKeys: 2, prodNullKeys: 1 }))).toBe('2 dev rows and 1 prod row have a NULL key; they are left out of the matching.');
	});
	it('keyless columns show nulls and distinct values, prod to dev', () => {
		const c = { ...col('A', null), devNulls: 2, prodNulls: 0, devDistinct: 140, prodDistinct: 140 };
		expect(profileText(c, false)).toBe('nulls 0 to 2, distinct 140');
		expect(profileText(c, true)).toBe('nulls 0 to 2, distinct ~140');
	});
	it('names the key and its source, or says there is none', () => {
		expect(keyText(['ORDER_DATE', 'STORE_ID'], 'primaryKey')).toBe('key ORDER_DATE, STORE_ID (primary_key constraint)');
		expect(keyText([], null)).toBe('no key: counts, schema, nulls and distinct values only');
		expect(compareTitle(node())).toBe('Compare dev with prod, matching rows on order_id (unique_key config)');
		expect(compareTitle(node({ key: [], keySource: null }))).toMatch(/^Compare dev with prod\. No key found/);
	});
	it('schema lines read prod to dev', () => {
		expect(schemaLines(result())).toEqual(['added EXTRA (NUMBER(38,0))', 'retyped AMOUNT NUMBER(38,0) to NUMBER(38,2)']);
	});
	it('the footer names the build the compare read', () => {
		expect(footerText(stored(result()), null, NOW)).toBe('every row read, prod manifest from 2h ago, dev from run #12, built 5 min ago, compared 2 min ago');
		expect(footerText(stored(result({ samplePct: 10 })), null, NOW)).toMatch(/^10% of keys sampled on both sides, /);
		expect(footerText(stored(result({ key: [], approxDistinct: true })), null, NOW)).toMatch(/^distinct counts approximate, /);
	});
	it('no text uses em-dashes or interpuncts', () => {
		const r = result({ samplePct: 10, devNullKeys: 1 });
		const all = [rowsText(r), colsText(r), keyedText(r), nullKeysText(r), footerText(stored(r), null, NOW), ...schemaLines(r), compareTitle(node({ key: [] }))].join(' ');
		expect(all).not.toMatch(/[—·•]/);
	});
});

describe('compare: rows under a model', () => {
	it('nothing until a compare ran, failed or was cancelled', () => {
		expect(compareRows(undefined, false)).toEqual([]);
		expect(compareRows(node(), true)).toEqual([]);
		expect(compareRows(node({ error: 'boom' }), true).map((r) => r.kind)).toEqual(['cmpSummary']);
		expect(compareRows(node({ cancelled: true }), false).map((r) => r.kind)).toEqual(['cmpSummary']);
	});
	it('closed: the summary; open: schema, key, keys to show, columns, ignored and footer', () => {
		const n = node({ ignored: ['LOADED_AT'], result: stored(result()) });
		expect(compareRows(n, false).map((r) => r.kind)).toEqual(['cmpSummary']);
		expect(compareRows(n, true).map((r) => r.kind)).toEqual(['cmpSummary', 'cmpLine', 'cmpLine', 'cmpLine', 'cmpKeys', 'cmpHead', 'cmpCol', 'cmpCol', 'cmpIgnored', 'cmpFoot']);
		const ignored = compareRows(n, true).find((r) => r.kind === 'cmpIgnored');
		expect(ignored).toMatchObject({ column: 'LOADED_AT', now: true, pending: true });
		const noKey = node({ result: stored(result({ key: [], added: null, removed: null, changed: null, keyNote: 'The key column X is not in prod, so rows were not matched.', columnsAdded: [], columnsRetyped: [] })) });
		const lines = compareRows(noKey, true).filter((r) => r.kind === 'cmpLine');
		expect(lines.map((r) => (r.kind === 'cmpLine' ? r.text : ''))).toEqual(['no key: counts, schema, nulls and distinct values only', 'The key column X is not in prod, so rows were not matched.']);
	});
	it('a model not found in prod has nothing to expand', () => {
		const fresh = node({ result: stored(result({ inProd: false, prodRows: null })) });
		expect(compareRows(fresh, true)).toEqual([{ kind: 'cmpSummary', node: fresh, open: false, expandable: false }]);
	});
	it('offered on Production and My dev with a production manifest; Compare all skips blocked and busy', () => {
		const d = { prodConfigured: true, prodManifestAt: null, nodes: [node(), node({ blocked: 'A view, nothing stored' }), node({ phase: 'running' })] };
		expect(compareOffered('production', d)).toBe(true);
		expect(compareOffered('myDev', d)).toBe(true);
		expect(compareOffered('branch', d)).toBe(false);
		expect(compareOffered('production', { ...d, prodConfigured: false })).toBe(false);
		expect(compareNeedsProd('production', { ...d, prodConfigured: false })).toBe(true);
		expect(compareNeedsProd('branch', { ...d, prodConfigured: false })).toBe(false);
		expect(comparable(d)).toHaveLength(1);
		expect(comparing(d)).toBe(true);
		expect(comparing({ ...d, nodes: [node()] })).toBe(false);
	});
	it('an unsupported adapter is said once for the page', () => {
		const blocked = node({ blocked: UNSUPPORTED, blockedDetail: 'this project uses bigquery.' });
		expect(unsupportedNote({ prodConfigured: true, prodManifestAt: null, nodes: [blocked, blocked] })).toBe('this project uses bigquery.');
		expect(unsupportedNote({ prodConfigured: true, prodManifestAt: null, nodes: [blocked, node()] })).toBeNull();
	});
});
