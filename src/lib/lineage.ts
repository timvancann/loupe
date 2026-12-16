// Lineage view logic: merging expansions into one neighbourhood, lens categories, column lineage
// highlighting, keyboard walking and the elkjs layered layout. No Svelte here.

import ELK from 'elkjs/lib/elk.bundled.js';
import type { ColumnEdge, GraphNode, Lineage, TestCounts } from './api';
import { statusKind, TYPE_TONES, type StatusKind } from './status';

export const NODE_W = 180;
export const NODE_H = 32;
export const COL_ROW_H = 20;

/**
 * Union of two lineage fetches. A node's hidden flags are ANDed: `false` in any fetch means all of
 * its neighbours in that direction were in that fetch, and the merged set is a superset of it.
 */
export function mergeLineage(a: Lineage, b: Lineage): Lineage {
	const byId = new Map<string, GraphNode>();
	for (const n of a.nodes) byId.set(n.uniqueId, n);
	for (const n of b.nodes) {
		const old = byId.get(n.uniqueId);
		byId.set(
			n.uniqueId,
			old
				? {
						...n,
						hasHiddenParents: old.hasHiddenParents && n.hasHiddenParents,
						hasHiddenChildren: old.hasHiddenChildren && n.hasHiddenChildren
					}
				: n
		);
	}
	const seen = new Set<string>();
	const edges: [string, string][] = [];
	for (const e of [...a.edges, ...b.edges]) {
		const k = `${e[0]}\u0000${e[1]}`;
		if (!seen.has(k)) {
			seen.add(k);
			edges.push(e);
		}
	}
	return { nodes: [...byId.values()], edges };
}

// ---- keeping a big neighbourhood readable ----

/** Most nodes shown in one level of the default neighbourhood before it is collapsed. */
export const MAX_PER_LEVEL = 12;

export interface Trimmed {
	/** nodes left out of the view */
	hidden: Set<string>;
	/** direct parents / children behind the "+N more" node, by direction */
	more: { up: string[]; down: string[] };
}

/** Levels by shortest distance from `focus` in one direction: levels[0] are direct neighbours. */
function levels(l: Lineage, focus: string, dir: 'up' | 'down'): string[][] {
	const seen = new Set([focus]);
	const out: string[][] = [];
	let frontier = [focus];
	while (frontier.length) {
		const next: string[] = [];
		for (const id of frontier)
			for (const [p, c] of l.edges) {
				const other = dir === 'up' ? (c === id ? p : null) : p === id ? c : null;
				if (other && !seen.has(other)) {
					seen.add(other);
					next.push(other);
				}
			}
		if (next.length) out.push(next);
		frontier = next;
	}
	return out;
}

/**
 * Hides what would make the default neighbourhood unreadable. Per direction: when the direct
 * neighbours exceed `max`, the first `max - 1` by name stay, the rest go behind a "+N more" node
 * and all deeper levels are hidden; otherwise the first deeper level wider than `max` and
 * everything beyond it is hidden (the nodes before it keep their + stubs).
 */
export function trimNeighbourhood(l: Lineage, focus: string, max = MAX_PER_LEVEL): Trimmed {
	const name = new Map(l.nodes.map((n) => [n.uniqueId, n.name]));
	const hidden = new Set<string>();
	const more = { up: [] as string[], down: [] as string[] };
	for (const dir of ['up', 'down'] as const) {
		const lv = levels(l, focus, dir);
		let cut = lv.findIndex((level) => level.length > max);
		if (cut === -1) continue;
		if (cut === 0) {
			const sorted = [...lv[0]].sort((a, b) => (name.get(a) ?? a).localeCompare(name.get(b) ?? b));
			more[dir] = sorted.slice(max - 1);
			for (const id of more[dir]) hidden.add(id);
			cut = 1;
		}
		for (const level of lv.slice(cut)) for (const id of level) hidden.add(id);
	}
	return { hidden, more };
}

// ---- expanding and collapsing ----

/** One + click: the nodes it fetched, so its - can take them away again. */
export interface Expansion {
	id: string;
	dir: 'up' | 'down';
	added: string[];
}

/**
 * Ids in view: the base neighbourhood plus what every expansion added, as long as the node it was
 * expanded from is itself in view (so collapsing an expansion also drops the ones made from its
 * nodes). `held` ids (behind a "+N more" node) stay out.
 */
export function visibleIds(base: Iterable<string>, expansions: Expansion[], held: Set<string>): Set<string> {
	const vis = new Set([...base].filter((id) => !held.has(id)));
	const pending = [...expansions];
	let grew = true;
	while (grew) {
		grew = false;
		for (let i = pending.length - 1; i >= 0; i--) {
			if (!vis.has(pending[i].id)) continue;
			for (const id of pending[i].added) if (!held.has(id)) vis.add(id);
			pending.splice(i, 1);
			grew = true;
		}
	}
	return vis;
}

/** The expansions left after collapsing `id`'s `dir` side: also drops those whose node leaves the view. */
export function collapseExpansion(
	base: Iterable<string>,
	expansions: Expansion[],
	held: Set<string>,
	id: string,
	dir: 'up' | 'down'
): Expansion[] {
	const rest = expansions.filter((e) => !(e.id === id && e.dir === dir));
	const vis = visibleIds(base, rest, held);
	return rest.filter((e) => vis.has(e.id));
}

/** The lineage without hidden nodes; a node with a hidden neighbour gets its + stub. */
export function visibleLineage(l: Lineage, hidden: Set<string>): Lineage {
	if (!hidden.size) return l;
	const edges = l.edges.filter(([p, c]) => !hidden.has(p) && !hidden.has(c));
	const nodes = l.nodes
		.filter((n) => !hidden.has(n.uniqueId))
		.map((n) => {
			const hp = n.hasHiddenParents || l.edges.some(([p, c]) => c === n.uniqueId && hidden.has(p));
			const hc = n.hasHiddenChildren || l.edges.some(([p, c]) => p === n.uniqueId && hidden.has(c));
			return hp === n.hasHiddenParents && hc === n.hasHiddenChildren
				? n
				: { ...n, hasHiddenParents: hp, hasHiddenChildren: hc };
		});
	return { nodes, edges };
}

// ---- showing only some resource types ----

/** Depth for a full walk: the backend stops when nothing is left. */
export const FULL = 4294967295;
/** stroke of an edge standing in for left-out nodes */
export const VIA_DASH = '4 4';

/** Resource types the lineage filter always offers, in this order; others present follow. */
export const TYPE_ORDER = ['model', 'source', 'seed', 'snapshot', 'exposure'];

export interface TypeFiltered {
	lineage: Lineage;
	/** "parent\0child" -> how many left-out nodes the dashed edge stands for */
	via: Map<string, number>;
}

/**
 * The lineage with only nodes of the `only` types (`keep` always stays; null keeps all). Two
 * shown nodes connected only through left-out nodes get a via edge, so connectivity survives:
 * with only exposures and sources shown, each source that feeds the exposure links to it.
 */
export function filterTypes(l: Lineage, only: Set<string> | null, keep: string): TypeFiltered {
	if (!only) return { lineage: l, via: new Map() };
	const type = new Map(l.nodes.map((n) => [n.uniqueId, n.resourceType]));
	const shown = (id: string) => id === keep || only.has(type.get(id) ?? '');
	const kids = new Map<string, string[]>();
	const pars = new Map<string, string[]>();
	for (const [p, c] of l.edges) {
		if (!type.has(p) || !type.has(c)) continue;
		kids.set(p, [...(kids.get(p) ?? []), c]);
		pars.set(c, [...(pars.get(c) ?? []), p]);
	}
	/** left-out nodes reachable from `id` through left-out nodes only, and the shown nodes beyond them */
	const through = (id: string, adj: Map<string, string[]>) => {
		const hidden = new Set<string>();
		const ends = new Set<string>();
		const stack = (adj.get(id) ?? []).filter((x) => !shown(x));
		for (const x of stack) hidden.add(x);
		while (stack.length) {
			for (const y of adj.get(stack.pop()!) ?? []) {
				if (shown(y)) ends.add(y);
				else if (!hidden.has(y)) {
					hidden.add(y);
					stack.push(y);
				}
			}
		}
		return { hidden, ends };
	};
	const upMemo = new Map<string, Set<string>>();
	const up = (id: string) => upMemo.get(id) ?? upMemo.set(id, through(id, pars).hidden).get(id)!;

	const nodes = l.nodes.filter((n) => shown(n.uniqueId));
	const edges = l.edges.filter(([p, c]) => shown(p) && shown(c));
	const direct = new Set(edges.map(([p, c]) => edgeKey(p, c)));
	const via = new Map<string, number>();
	for (const n of nodes) {
		const down = through(n.uniqueId, kids);
		for (const end of down.ends) {
			const k = edgeKey(n.uniqueId, end);
			if (direct.has(k) || end === n.uniqueId) continue;
			const into = up(end);
			via.set(k, [...down.hidden].filter((h) => into.has(h)).length);
			edges.push([n.uniqueId, end]);
		}
	}
	return { lineage: { nodes, edges }, via };
}

// ---- lenses ----

export type Lens = 'type' | 'layer' | 'status' | 'tests' | 'materialization' | 'score';
/** `score` (dbt-score) is offered only when the project declares dbt-score. */
export const LENSES: { id: Lens; label: string }[] = [
	{ id: 'type', label: 'Type' },
	{ id: 'layer', label: 'Layer' },
	{ id: 'status', label: 'Status' },
	{ id: 'tests', label: 'Tests' },
	{ id: 'materialization', label: 'Materialization' },
	{ id: 'score', label: 'dbt-score' }
];

/**
 * A lens category: `tone` names a CSS colour token (cat-1..6, ok, err, warn, accent, muted).
 * Status-like lenses also carry a `glyph`, so the legend never relies on colour alone.
 */
export interface Category {
	key: string;
	label: string;
	tone: string;
	glyph?: StatusKind;
}

export type TestRollup = 'fail' | 'pass' | 'notRun' | 'none';

/** One word for a node's tests: any failing, none run, passing (of those run), or no tests. */
export function testRollup(c: TestCounts): TestRollup {
	if (!c.total) return 'none';
	if (c.failing) return 'fail';
	if (!c.run) return 'notRun';
	return 'pass';
}

const ROLLUP: Record<TestRollup, Category> = {
	fail: { key: 'fail', label: 'tests fail', tone: 'err', glyph: 'error' },
	pass: { key: 'pass', label: 'tests pass', tone: 'ok', glyph: 'success' },
	notRun: { key: 'notRun', label: 'tests not run', tone: 'muted', glyph: 'never' },
	none: { key: 'none', label: 'no tests', tone: 'muted', glyph: 'skipped' }
};

/** Sources: their latest result is a freshness check. */
function freshnessCategory(status: string | null): Category {
	switch ((status ?? '').toLowerCase()) {
		case 'pass':
		case 'success':
			return { key: 'fresh', label: 'fresh', tone: 'ok', glyph: 'success' };
		case 'warn':
			return { key: 'staleWarn', label: 'stale, past warn limit', tone: 'warn', glyph: 'stale' };
		case 'error':
			return { key: 'staleError', label: 'stale, past error limit', tone: 'err', glyph: 'stale' };
		case 'runtime error':
			return { key: 'freshnessFailed', label: 'freshness check failed', tone: 'err', glyph: 'error' };
		default:
			return { key: 'none', label: 'no status', tone: 'muted' };
	}
}

const LAYER_TONES: Record<string, string> = {
	staging: 'cat-1',
	intermediate: 'cat-2',
	marts: 'cat-3',
	other: 'cat-6'
};
const MAT_TONES: Record<string, string> = {
	table: 'cat-1',
	view: 'cat-3',
	incremental: 'cat-2',
	ephemeral: 'cat-4',
	snapshot: 'cat-5'
};
const STATUS_TONES: Record<string, string> = {
	success: 'ok',
	error: 'err',
	warn: 'warn',
	running: 'accent',
	skipped: 'muted',
	stale: 'warn',
	never: 'muted',
	none: 'muted'
};

/** Category of a node under a lens. `live` (the active run's status) wins over the stored one. */
export function lensCategory(n: GraphNode, lens: Lens, live: string | null = null): Category {
	switch (lens) {
		case 'type':
			return { key: n.resourceType, label: n.resourceType, tone: TYPE_TONES[n.resourceType] ?? 'cat-6' };
		case 'layer':
			return { key: n.layer, label: n.layer, tone: LAYER_TONES[n.layer] };
		case 'materialization': {
			const m = n.materialized ?? 'none';
			return { key: m, label: n.materialized ?? 'not materialized', tone: MAT_TONES[m] ?? 'cat-6' };
		}
		case 'status': {
			if (n.resourceType === 'source' && !live) return freshnessCategory(n.status);
			const kind = statusKind(live ?? n.status);
			return kind === 'none'
				? { key: kind, label: 'no status', tone: STATUS_TONES[kind] }
				: { key: kind, label: kind, tone: STATUS_TONES[kind], glyph: kind };
		}
		case 'tests':
			return ROLLUP[testRollup(n.tests)];
		case 'score':
			return n.scoreFailing == null
				? { key: 'unscored', label: 'not scored', tone: 'muted' }
				: n.scoreFailing
					? { key: 'fail', label: 'fails dbt-score', tone: 'err', glyph: 'error' }
					: { key: 'pass', label: 'passes dbt-score', tone: 'ok', glyph: 'success' };
	}
}

/** Distinct categories present, in first-seen order, for the legend. */
export function legend(nodes: GraphNode[], lens: Lens, live: Record<string, string> = {}): Category[] {
	const out = new Map<string, Category>();
	for (const n of nodes) {
		const c = lensCategory(n, lens, live[n.uniqueId] ?? null);
		if (!out.has(c.key)) out.set(c.key, c);
	}
	return [...out.values()];
}

// ---- column lineage ----

export type Evolution = 'passthrough' | 'rename' | 'transformation';

export function evolutionOf(s: string): Evolution {
	const v = s.toLowerCase();
	if (v.startsWith('pass')) return 'passthrough';
	if (v.startsWith('rename')) return 'rename';
	return 'transformation';
}

export const EVOLUTION_DASH: Record<Evolution, string> = {
	passthrough: '',
	rename: '6 4',
	transformation: '1.5 3'
};

export interface ColumnHighlight {
	/** node id -> involved column names, in first-seen order */
	columns: Map<string, string[]>;
	/** "parent\0child" -> evolution of the strongest change on that node edge */
	edges: Map<string, Evolution>;
}

const RANK: Record<Evolution, number> = { passthrough: 0, rename: 1, transformation: 2 };

export function columnHighlight(focusNode: string, focusColumn: string, edges: ColumnEdge[]): ColumnHighlight {
	const columns = new Map<string, string[]>();
	const add = (node: string, col: string) => {
		const list = columns.get(node) ?? [];
		if (!list.includes(col)) list.push(col);
		columns.set(node, list);
	};
	add(focusNode, focusColumn);
	const out = new Map<string, Evolution>();
	for (const e of edges) {
		add(e.parentNode, e.parentColumn);
		add(e.childNode, e.childColumn);
		const k = edgeKey(e.parentNode, e.childNode);
		const ev = evolutionOf(e.evolution);
		const prev = out.get(k);
		if (!prev || RANK[ev] > RANK[prev]) out.set(k, ev);
	}
	return { columns, edges: out };
}

export const edgeKey = (parent: string, child: string) => `${parent}\u0000${child}`;

/** Above this many nodes the selector page draws types only (ruling 16). */
export const MAX_NAMED = 300;

/** Node ids whose name contains the query (case-insensitive), in the given order; none for "". */
export function searchNodes(nodes: { uniqueId: string; name: string }[], query: string): string[] {
	const q = query.trim().toLowerCase();
	if (!q) return [];
	return nodes.filter((n) => n.name.toLowerCase().includes(q)).map((n) => n.uniqueId);
}

/** Edge kinds in the legend, in dbt's order. */
export const EVOLUTION_LABEL: Record<Evolution, string> = {
	passthrough: 'passthrough',
	rename: 'renamed',
	transformation: 'transformed'
};

/** The column a trace is centred on: any node's, not only the page's. */
export interface ColumnTrace {
	node: string;
	column: string;
}

/** A click on a column row: trace from there; the traced column itself ends the trace. */
export function pivotTrace(cur: ColumnTrace | null, node: string, column: string): ColumnTrace | null {
	return cur && cur.node === node && cur.column === column ? null : { node, column };
}

/** Column rows a node shows: the ones in the trace, or all of them when expanded. */
export function columnRows(n: GraphNode, traced: string[], expanded: boolean): string[] {
	if (!expanded) return traced;
	const lower = new Set(n.columns.map((c) => c.toLowerCase()));
	return [...n.columns, ...traced.filter((c) => !lower.has(c.toLowerCase()))];
}

export function nodeHeight(columnRows: number): number {
	return NODE_H + columnRows * COL_ROW_H + (columnRows ? 4 : 0);
}

// ---- keyboard walking ----

export type Direction = 'left' | 'right' | 'up' | 'down';

/**
 * Next node from `from`: left goes to a parent, right to a child (the one nearest vertically),
 * up and down to the nearest node in the same column.
 */
export function walk(
	from: string,
	dir: Direction,
	edges: [string, string][],
	pos: Map<string, { x: number; y: number }>
): string | null {
	const here = pos.get(from);
	if (!here) return null;
	let candidates: string[];
	if (dir === 'left') candidates = edges.filter(([, c]) => c === from).map(([p]) => p);
	else if (dir === 'right') candidates = edges.filter(([p]) => p === from).map(([, c]) => c);
	else
		candidates = [...pos.entries()]
			.filter(([id, p]) => id !== from && Math.abs(p.x - here.x) < 1 && (dir === 'up' ? p.y < here.y : p.y > here.y))
			.map(([id]) => id);
	let best: string | null = null;
	let bestD = Infinity;
	for (const id of candidates) {
		const p = pos.get(id);
		if (!p) continue;
		const d = Math.abs(p.y - here.y);
		if (d < bestD) {
			bestD = d;
			best = id;
		}
	}
	return best;
}

// ---- layout ----

const elk = new ELK();

export interface Placed {
	x: number;
	y: number;
	height: number;
}

/**
 * Layered left-to-right layout. `rows` gives extra column rows per node (column lineage); `layerGap`
 * is wider when edges carry "via N hidden" labels.
 */
export async function layout(
	lineage: { nodes: { uniqueId: string }[]; edges: [string, string][] },
	rows: Map<string, number> = new Map(),
	layerGap = 64,
	/** a fixed node size instead of the 180-wide node with column rows (the types-only view) */
	size: { w: number; h: number; gap: number } | null = null
): Promise<Map<string, Placed>> {
	const ids = new Set(lineage.nodes.map((n) => n.uniqueId));
	const graph = {
		id: 'root',
		layoutOptions: {
			'elk.algorithm': 'layered',
			'elk.direction': 'RIGHT',
			'elk.layered.spacing.nodeNodeBetweenLayers': String(layerGap),
			'elk.spacing.nodeNode': String(size?.gap ?? 14),
			'elk.layered.nodePlacement.strategy': 'BRANDES_KOEPF',
			'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES'
		},
		children: lineage.nodes.map((n) => ({
			id: n.uniqueId,
			width: size?.w ?? NODE_W,
			height: size?.h ?? nodeHeight(rows.get(n.uniqueId) ?? 0)
		})),
		edges: lineage.edges
			.filter(([p, c]) => ids.has(p) && ids.has(c))
			.map(([p, c], i) => ({ id: `e${i}`, sources: [p], targets: [c] }))
	};
	const res = await elk.layout(graph);
	const out = new Map<string, Placed>();
	for (const c of res.children ?? []) out.set(c.id, { x: c.x ?? 0, y: c.y ?? 0, height: c.height ?? NODE_H });
	return out;
}
