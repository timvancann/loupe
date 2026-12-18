import { describe, expect, it } from 'vitest';
import type { GraphNode, Lineage, NodeResult, RunSummary, RunUpdate, TreeItem } from './api';
import { allKeys, ancestorKeys, buildTree } from './tree';
import { tabsFor } from './paths';
import { isEmail, isWebUrl } from './links';
import { formatAge, formatDuration, formatScore, formatValue, scoreRuleStatus, secondsBetween } from './format';
import { isTypingTarget, matchKey, scopedCommand, type KeyContext } from './keys';
import {
	collapseExpansion, columnHighlight, filterTypes, layout, legend, lensCategory, mergeLineage, nodeHeight, trimNeighbourhood, visibleIds,
	visibleLineage, walk, NODE_H, type Expansion
} from './lineage';
import { applySnapshot, applyUpdate, isShowing, progress, RunQueue, activeChangeBuild } from './runState';
import { commandVerb, doneCount, formatCounts, statusKind } from './status';
import { buildTimeline, deltas, ticks } from './timeline';

describe('dbt-score', () => {
	it('shows one decimal, never rounding up to a perfect score', () => {
		expect(formatScore(9.9973)).toBe('9.9');
		expect(formatScore(9.5238)).toBe('9.5');
		expect(formatScore(10)).toBe('10.0');
		expect(formatScore(6.2)).toBe('6.2');
		expect(formatScore(null)).toBe('');
	});
	it('maps rule results to glyph words', () => {
		expect(scoreRuleStatus('OK')).toBe('pass');
		expect(scoreRuleStatus('ERR')).toBe('error');
		expect(scoreRuleStatus('WARN')).toBe('warn');
		expect(scoreRuleStatus('whatever')).toBe('warn');
	});
});

describe('status', () => {
	it('maps dbt words to glyph kinds', () => {
		expect(statusKind('pass')).toBe('success');
		expect(statusKind('fail')).toBe('error');
		expect(statusKind('warn')).toBe('warn');
		expect(statusKind('started')).toBe('running');
		expect(statusKind('cancelled')).toBe('skipped');
		expect(statusKind('skipped')).toBe('skipped');
		expect(statusKind('stale')).toBe('stale');
		expect(statusKind('never')).toBe('never');
		expect(statusKind('not run')).toBe('never');
		expect(statusKind('Runtime Error')).toBe('error');
		expect(statusKind(null)).toBe('none');
		expect(statusKind('not configured')).toBe('none');
	});
	it('formats counts in a fixed order without zeros', () => {
		expect(formatCounts({ skipped: 12, error: 2, success: 198, warn: 0 })).toBe('198 ok 2 err 12 skip');
		expect(formatCounts({})).toBe('');
		expect(doneCount({ success: 3, error: 1, running: 2 })).toBe(4);
	});
	it('takes the verb of a command', () => {
		expect(commandVerb('dbt build -s +orders')).toBe('build');
		expect(commandVerb('test')).toBe('test');
	});
});

describe('format', () => {
	it('formats durations', () => {
		expect(formatDuration(4.25)).toBe('4.3s');
		expect(formatDuration(14.2)).toBe('14.2s');
		expect(formatDuration(192)).toBe('3:12');
		expect(formatDuration(3723)).toBe('1:02:03');
		expect(formatDuration(null)).toBe('');
	});
	it('formats config and meta values compactly', () => {
		expect(formatValue('check')).toBe('check');
		expect(formatValue(['a', 'b'])).toBe('a, b');
		expect(formatValue(true)).toBe('true');
		expect(formatValue({ dagster: { group: 'g' }, ids: [1, 2] })).toBe('{dagster: {group: g}, ids: [1, 2]}');
		expect(formatValue(null)).toBe('');
	});
	it('formats ages', () => {
		const now = Date.parse('2026-12-10T12:00:00Z');
		expect(formatAge('2026-12-10T11:59:50Z', now)).toBe('just now');
		expect(formatAge('2026-12-10T11:56:00Z', now)).toBe('4 min ago');
		expect(formatAge('2026-12-10T10:00:00Z', now)).toBe('2h ago');
		expect(formatAge('2026-12-07T12:00:00Z', now)).toBe('3d ago');
		expect(secondsBetween('2026-12-10T11:59:00Z', '2026-12-10T12:00:00Z')).toBe(60);
	});
});

describe('keys', () => {
	const ctx: KeyContext = { inInput: false, model: true, pending: null };
	it('maps global shortcuts', () => {
		expect(matchKey({ key: 'k', metaKey: true }, ctx)).toEqual({ type: 'search' });
		expect(matchKey({ key: 'O', metaKey: true, shiftKey: true }, ctx)).toEqual({ type: 'switchProject' });
		expect(matchKey({ key: '.', metaKey: true }, { ...ctx, inInput: true })).toEqual({ type: 'cancelRun' });
		expect(matchKey({ key: '[', metaKey: true }, ctx)).toEqual({ type: 'back' });
		expect(matchKey({ key: 'k', ctrlKey: true }, { ...ctx, ctrlIsMod: true })).toEqual({ type: 'search' });
	});
	it('ignores single keys while typing', () => {
		expect(matchKey({ key: '/' }, { ...ctx, inInput: true })).toBeNull();
		expect(matchKey({ key: 'b' }, { ...ctx, inInput: true })).toBeNull();
	});
	it('handles model page keys and the scope chord', () => {
		expect(matchKey({ key: '3' }, ctx)).toEqual({ type: 'tab', index: 2 });
		expect(matchKey({ key: 'b' }, ctx)).toEqual({ type: 'pickScope', verb: 'build' });
		expect(matchKey({ key: 'u' }, { ...ctx, pending: 'build' })).toEqual({ type: 'runScoped', verb: 'build', scope: 'upstream' });
		expect(matchKey({ key: 'Enter' }, { ...ctx, pending: 'test' })).toEqual({ type: 'runScoped', verb: 'test', scope: 'only' });
		expect(matchKey({ key: 'x' }, { ...ctx, pending: 'run' })).toEqual({ type: 'cancelScope' });
		expect(matchKey({ key: 'c' }, ctx)).toEqual({ type: 'copyRelation' });
		expect(matchKey({ key: 'c' }, { ...ctx, codeTab: true })).toEqual({ type: 'codeView', view: 'compiled' });
		expect(matchKey({ key: '3' }, { ...ctx, model: false })).toBeNull();
	});
	it('builds scoped commands', () => {
		expect(scopedCommand('build', 'orders', 'upstream')).toBe('build -s +orders');
		expect(scopedCommand('run', 'orders', 'downstream')).toBe('run -s orders+');
		expect(scopedCommand('test', 'orders', 'only')).toBe('test -s orders');
	});
	it('detects typing targets', () => {
		expect(isTypingTarget(null)).toBe(false);
		expect(isTypingTarget({ tagName: 'TEXTAREA' } as unknown as EventTarget)).toBe(true);
		expect(isTypingTarget({ tagName: 'INPUT', type: 'checkbox' } as unknown as EventTarget)).toBe(false);
		expect(isTypingTarget({ tagName: 'DIV', isContentEditable: true } as unknown as EventTarget)).toBe(true);
	});
});

const summary = (id: number, status: RunSummary['status'] = 'running'): RunSummary => ({
	id, projectId: 1, command: 'build', target: null, deferred: false, status,
	startedAt: null, finishedAt: null, counts: {}, total: 3, source: 'local', gitSha: null, gitBranch: null, firstFailure: null
});
const upd = (runId: number, seq: number, nodes: Record<string, string>, finished = false): RunUpdate => ({
	projectId: 1, runId, seq, nodes, log: [`l${seq}`], summary: summary(runId, finished ? 'success' : 'running'), finished
});

describe('runState', () => {
	it('finishes the running job once while a later Changes build is queued', () => {
		const q = new RunQueue();
		q.update(upd(1, 1, {}));
		const queued = { ...summary(2, 'queued'), changeBuild: 'changed' as const };
		q.update({ ...upd(2, 2, {}), summary: queued });
		expect(q.showing?.runId).toBe(1);
		expect(activeChangeBuild(q.active)?.id).toBe(2);
		expect(q.update(upd(1, 3, {}, true))).toBe(true);
		expect(q.update(upd(1, 3, {}, true))).toBe(false);
		expect(q.showing?.runId).toBe(2);
		q.update({ ...upd(2, 4, {}, true), summary: summary(2, 'cancelled') });
		q.restore({ summary: queued, nodes: {}, logTail: [], seq: 2 }, [queued]);
		expect(activeChangeBuild(q.active)).toBeUndefined();
		expect(q.showing?.finished).toBe(true);
	});
	it('merges updates and drops stale ones', () => {
		let s = applyUpdate(null, upd(5, 1, { a: 'running' }));
		s = applyUpdate(s, upd(5, 2, { a: 'success', b: 'running' }));
		const before = s;
		s = applyUpdate(s, upd(5, 2, { a: 'error' }));
		expect(s).toBe(before);
		expect(s!.nodes).toEqual({ a: 'success', b: 'running' });
		expect(s!.log).toEqual(['l1', 'l2']);
		expect(progress(s!)).toEqual({ done: 1, total: 3, errors: 0 });
	});
	it('starts fresh on a new run and ignores older runs', () => {
		let s = applyUpdate(null, upd(5, 9, { a: 'success' }));
		s = applyUpdate(s, upd(6, 1, { b: 'running' }));
		expect(s!.nodes).toEqual({ b: 'running' });
		expect(applyUpdate(s, upd(5, 10, { a: 'error' }))).toBe(s);
	});
	it('applies a snapshot only when newer', () => {
		const s = applyUpdate(null, upd(5, 4, { a: 'success' }));
		const snap = { summary: summary(5), nodes: { a: 'running' }, logTail: [], seq: 3 };
		expect(applySnapshot(s, snap)).toBe(s);
		expect(applySnapshot(s, { ...snap, seq: 7 })!.nodes).toEqual({ a: 'running' });
		expect(applySnapshot(null, null)).toBeNull();
		const fresh = applySnapshot(null, snap)!;
		expect(applyUpdate(fresh, upd(5, 3, { a: 'error' }))).toBe(fresh);
	});
	it('holds a finished run for 10 seconds', () => {
		const s = applyUpdate(null, upd(5, 1, {}, true), 1000)!;
		expect(isShowing(s, 5000)).toBe(true);
		expect(isShowing(s, 12000)).toBe(false);
	});
});

const gn = (id: string, hp = false, hc = false, extra: Partial<GraphNode> = {}): GraphNode => ({
	uniqueId: id, name: id, resourceType: 'model', materialized: 'table', status: null, layer: 'marts',
	hasHiddenParents: hp, hasHiddenChildren: hc, columns: [], scoreFailing: null, tests: { total: 0, failing: 0, run: 0 }, ...extra
});

describe('lineage', () => {
	it('merges expansions and ANDs hidden flags', () => {
		const a: Lineage = { nodes: [gn('x', true, false), gn('y')], edges: [['x', 'y']] };
		const b: Lineage = { nodes: [gn('w'), gn('x', false, true)], edges: [['w', 'x']] };
		const m = mergeLineage(a, b);
		expect(m.nodes.map((n) => n.uniqueId).sort()).toEqual(['w', 'x', 'y']);
		const x = m.nodes.find((n) => n.uniqueId === 'x')!;
		expect([x.hasHiddenParents, x.hasHiddenChildren]).toEqual([false, false]);
		expect(mergeLineage(m, b).edges).toHaveLength(2);
	});
	it('colours by lens, live status first', () => {
		const n = gn('x', false, false, { status: 'success', layer: 'staging', materialized: null });
		expect(lensCategory(n, 'layer').key).toBe('staging');
		expect(lensCategory(n, 'status').tone).toBe('ok');
		expect(lensCategory(n, 'status', 'running').key).toBe('running');
		expect(lensCategory(n, 'materialization').label).toBe('not materialized');
		expect(legend([n, gn('y')], 'type')).toHaveLength(1);
		expect(lensCategory(n, 'score').key).toBe('unscored');
		expect(lensCategory(gn('f', false, false, { scoreFailing: true }), 'score').tone).toBe('err');
		expect(lensCategory(gn('p', false, false, { scoreFailing: false }), 'score').key).toBe('pass');
	});
	it('collects involved columns and the strongest evolution per edge', () => {
		const h = columnHighlight('c', 'amount', [
			{ parentNode: 'a', parentColumn: 'amt', childNode: 'c', childColumn: 'amount', evolution: 'Rename' },
			{ parentNode: 'a', parentColumn: 'cents', childNode: 'c', childColumn: 'amount', evolution: 'Transformation' },
			{ parentNode: 'c', parentColumn: 'amount', childNode: 'd', childColumn: 'amount', evolution: 'Passthrough' }
		]);
		expect(h.columns.get('a')).toEqual(['amt', 'cents']);
		expect(h.columns.get('c')).toEqual(['amount']);
		expect(h.edges.get('a\u0000c')).toBe('transformation');
		expect(h.edges.get('c\u0000d')).toBe('passthrough');
	});
	it('collapses a wide fan-in behind "+N more" and hides deeper levels', () => {
		const parents = Array.from({ length: 5 }, (_, i) => `p${i}`);
		const l: Lineage = {
			nodes: [gn('f'), gn('c'), gn('g1'), ...parents.map((p) => gn(p))],
			edges: [...parents.map((p) => [p, 'f'] as [string, string]), ['g1', 'p0'], ['f', 'c']]
		};
		const t = trimNeighbourhood(l, 'f', 3);
		expect(t.more).toEqual({ up: ['p2', 'p3', 'p4'], down: [] });
		expect([...t.hidden].sort()).toEqual(['g1', 'p2', 'p3', 'p4']);
		const v = visibleLineage(l, t.hidden);
		expect(v.nodes.map((n) => n.uniqueId).sort()).toEqual(['c', 'f', 'p0', 'p1']);
		expect(v.nodes.find((n) => n.uniqueId === 'p0')!.hasHiddenParents).toBe(true);
		expect(v.edges).toHaveLength(3);
	});
	it('hides a wide second level but keeps the first', () => {
		const gps = Array.from({ length: 4 }, (_, i) => `g${i}`);
		const l: Lineage = {
			nodes: [gn('f'), gn('p'), ...gps.map((g) => gn(g))],
			edges: [['p', 'f'], ...gps.map((g) => [g, 'p'] as [string, string])]
		};
		const t = trimNeighbourhood(l, 'f', 3);
		expect(t.more.up).toEqual([]);
		expect([...t.hidden].sort()).toEqual(gps);
		expect(trimNeighbourhood(l, 'f', 4).hidden.size).toBe(0);
	});
	it('collapses an expansion without dropping nodes reachable another way', () => {
		const base = ['f', 'p'];
		const exps: Expansion[] = [
			{ id: 'p', dir: 'up', added: ['g1', 'g2'] },
			{ id: 'f', dir: 'down', added: ['c', 'g2'] },
			{ id: 'g1', dir: 'up', added: ['h'] }
		];
		expect([...visibleIds(base, exps, new Set())].sort()).toEqual(['c', 'f', 'g1', 'g2', 'h', 'p']);
		expect([...visibleIds(base, exps, new Set(['c']))]).not.toContain('c');
		const rest = collapseExpansion(base, exps, new Set(), 'p', 'up');
		// g1's expansion goes with it; g2 stays through f's
		expect(rest.map((e) => e.id)).toEqual(['f']);
		expect([...visibleIds(base, rest, new Set())].sort()).toEqual(['c', 'f', 'g2', 'p']);
	});
	it('keeps connectivity through left-out types with counted via edges', () => {
		const t = (id: string, resourceType: string) => gn(id, false, false, { resourceType });
		// s1 -> m1 -> m2 -> e ; s2 -> m2 ; s3 -> e directly ; m3 hangs off m1 only
		const l: Lineage = {
			nodes: [t('s1', 'source'), t('s2', 'source'), t('s3', 'source'), t('m1', 'model'), t('m2', 'model'), t('m3', 'model'), t('e', 'exposure')],
			edges: [['s1', 'm1'], ['m1', 'm2'], ['m2', 'e'], ['s2', 'm2'], ['s3', 'e'], ['m1', 'm3']]
		};
		expect(filterTypes(l, null, 'e').lineage).toBe(l);
		const f = filterTypes(l, new Set(['source']), 'e');
		expect(f.lineage.nodes.map((n) => n.uniqueId).sort()).toEqual(['e', 's1', 's2', 's3']);
		expect(f.lineage.edges.map((e) => e.join('>')).sort()).toEqual(['s1>e', 's2>e', 's3>e']);
		// m3 is not on the s1 -> e path
		expect(f.via.get('s1\u0000e')).toBe(2);
		expect(f.via.get('s2\u0000e')).toBe(1);
		expect(f.via.has('s3\u0000e')).toBe(false);
	});
	it('lays out left to right and walks with arrows', async () => {
		const l: Lineage = { nodes: [gn('a'), gn('b'), gn('c'), gn('d')], edges: [['a', 'c'], ['b', 'c'], ['c', 'd']] };
		const pos = await layout(l, new Map([['c', 2]]));
		expect(pos.get('a')!.x).toBeLessThan(pos.get('c')!.x);
		expect(pos.get('c')!.x).toBeLessThan(pos.get('d')!.x);
		expect(pos.get('c')!.height).toBe(nodeHeight(2));
		expect(pos.get('d')!.height).toBe(NODE_H);
		expect(walk('c', 'right', l.edges, pos)).toBe('d');
		expect(['a', 'b']).toContain(walk('c', 'left', l.edges, pos));
		const up = walk('b', 'up', l.edges, pos) ?? walk('b', 'down', l.edges, pos);
		expect(up).toBe('a');
	});
});

const res = (id: string, thread: string, start: number, end: number, t = 10): NodeResult => ({
	uniqueId: id, name: id, resourceType: 'model', status: 'success', thread,
	startedAt: new Date(1e12 + start * 1000).toISOString(), completedAt: new Date(1e12 + end * 1000).toISOString(),
	executionTime: t, message: null, failures: null
});

describe('timeline', () => {
	it('packs bars into lanes by overlap with offsets and marks the critical path', () => {
		const m = buildTimeline([res('b', 'Thread-10', 5, 9), res('a', 'Thread-2', 0, 4), res('c', 'Thread-2', 4, 12)], ['a', 'c']);
		expect(m.span).toBe(12);
		expect(m.rows.map((r) => r.lane)).toEqual([1, 2]);
		expect(m.rows[0].bars.map((b) => [b.uniqueId, b.start, b.critical])).toEqual([['a', 0, true], ['c', 4, true]]);
		expect(m.rows[1].bars.map((b) => [b.uniqueId, b.start])).toEqual([['b', 5]]);
		expect(buildTimeline([], []).rows).toEqual([]);
	});
	it('ignores thread ids: dbt v2 gives every node its own', () => {
		const m = buildTimeline([res('a', 'Thread-1', 0, 2), res('b', 'Thread-2', 2, 4), res('c', 'Thread-3', 4, 6)], []);
		expect(m.rows.length).toBe(1);
	});
	it('makes nice ticks', () => {
		expect(ticks(12)).toEqual([0, 2, 4, 6, 8, 10, 12]);
		expect(ticks(192).slice(0, 3)).toEqual([0, 50, 100]);
	});
	it('computes deltas vs a previous run', () => {
		const d = deltas([res('a', 't', 0, 1, 12), res('b', 't', 0, 1, 5)], [res('a', 't', 0, 1, 10)]);
		expect(d.get('a')).toBe(2);
		expect(d.has('b')).toBe(false);
	});
});

const item = (name: string, folder: string, type = 'model'): TreeItem => ({
	uniqueId: `${type}.p.${name}`, name, resourceType: type, folder, packageName: 'p', status: null
});

describe('links', () => {
	it('gives an href only to web and mail links', () => {
		expect(isWebUrl('https://app.powerbi.com/x')).toBe(true);
		expect(isWebUrl(' HTTP://x.nl ')).toBe(true);
		expect(isWebUrl('mailto:a@example.org')).toBe(true);
		expect(isWebUrl('javascript:alert(1)')).toBe(false);
		expect(isWebUrl(' javascript:alert(1)')).toBe(false);
		expect(isWebUrl('file:///etc/passwd')).toBe(false);
		expect(isWebUrl('/relative')).toBe(false);
		expect(isWebUrl(null)).toBe(false);
	});
	it('accepts plain email addresses only', () => {
		expect(isEmail('data@example.com')).toBe(true);
		expect(isEmail('javascript:alert(1)@x.nl')).toBe(false);
		expect(isEmail('a@example.org?subject=x')).toBe(false);
		expect(isEmail('not an email')).toBe(false);
	});
});

describe('tabs per resource type', () => {
	it('shows only tabs that make sense', () => {
		expect(tabsFor({ resourceType: 'model', rawCode: 'select 1' })).toEqual(['overview', 'lineage', 'code', 'columns', 'data']);
		expect(tabsFor({ resourceType: 'exposure', rawCode: null })).toEqual(['overview', 'lineage']);
		expect(tabsFor({ resourceType: 'source', rawCode: null })).toEqual(['overview', 'lineage', 'columns', 'data']);
		expect(tabsFor({ resourceType: 'snapshot', rawCode: null })).not.toContain('code');
		expect(tabsFor({ resourceType: 'analysis', rawCode: 'select 1' })).toEqual(['overview', 'lineage', 'code']);
	});
});

describe('tree', () => {
	const items = [
		item('cost', 'l1/azure/costmanagement'),
		item('usage', 'l1/azure/costmanagement'),
		item('fin', 'l3/bedrijfsvoering/financien'),
		item('top', ''),
		item('raw', 'l1/azure', 'source'),
		item('t1', 'l1', 'test')
	];
	it('nests folders instead of flattening paths', () => {
		const g = buildTree(items);
		expect(g.map((x) => x.type)).toEqual(['model', 'source']);
		const m = g[0].root;
		expect(m.count).toBe(4);
		expect(m.items.map((i) => i.name)).toEqual(['top']);
		expect(m.folders.map((f) => f.name)).toEqual(['l1', 'l3']);
		const cm = m.folders[0].folders[0].folders[0];
		expect([cm.name, cm.path, cm.key, cm.count]).toEqual(['costmanagement', 'l1/azure/costmanagement', 'model/l1/azure/costmanagement', 2]);
		expect(cm.items.map((i) => i.name)).toEqual(['cost', 'usage']);
	});
	it('keeps only matching branches under a filter', () => {
		const g = buildTree(items, 'FIN');
		expect(g).toHaveLength(1);
		expect(g[0].root.folders.map((f) => f.name)).toEqual(['l3']);
		expect(allKeys(g)).toEqual(['model', 'model/l3', 'model/l3/bedrijfsvoering', 'model/l3/bedrijfsvoering/financien']);
	});
	it('lists the keys above an item', () => {
		expect(ancestorKeys(items[0])).toEqual(['model', 'model/l1', 'model/l1/azure', 'model/l1/azure/costmanagement']);
		expect(ancestorKeys(items[3])).toEqual(['model']);
	});
});
