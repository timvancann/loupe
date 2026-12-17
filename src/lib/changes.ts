// Pure logic behind the Changes page (changes spec §2): filter chips, depth groups, row order,
// the flat row list the page windows, and the Build confirm threshold.

import type { ChangeBaseKind, ChangeKind, ChangeNode, ChangeSet, ImpactFlag, ImpactNode, TestCounts } from './api';
import type { CompareRow } from './compare';
import { nodeHref } from './paths';

export type Chip = 'changed' | 'downstream' | ImpactFlag;

/** The bases in switcher order; `slug` names the key binding (`changes-<slug>`). */
export const BASE_KINDS: { kind: ChangeBaseKind; label: string; key: string; slug: string }[] = [
	{ kind: 'uncommitted', label: 'Uncommitted', key: '1', slug: 'uncommitted' },
	{ kind: 'branch', label: 'Branch', key: '2', slug: 'branch' },
	{ kind: 'production', label: 'Production', key: '3', slug: 'production' },
	{ kind: 'myDev', label: 'My dev', key: '4', slug: 'my-dev' }
];

/** More nodes than this need a second click (or key press) within CONFIRM_MS. */
export const CONFIRM_ABOVE = 50;
export const CONFIRM_MS = 3000;
export const needsConfirm = (count: number) => count > CONFIRM_ABOVE;

/** Roots that can be built: deleted and disabled nodes are gone from the manifest. */
export const buildableRoots = (roots: ChangeNode[]) => roots.filter((r) => r.change !== 'deleted' && r.change !== 'disabled');

const GONE: ChangeKind[] = ['deleted', 'disabled'];
/** Added, modified and renamed first (in the backend's order), then deleted, then disabled. */
export function orderRoots(roots: ChangeNode[]): ChangeNode[] {
	const rank = (r: ChangeNode) => (GONE.includes(r.change) ? GONE.indexOf(r.change) + 1 : 0);
	return roots.map((r, i) => ({ r, i })).sort((a, b) => rank(a.r) - rank(b.r) || a.i - b.i).map(({ r }) => r);
}

export interface ChipCount {
	chip: Chip;
	label: string;
	count: number;
}

/** "4 changed", "37 downstream", then the flags that occur, e.g. "failing 2". */
export function chipCounts(set: ChangeSet): ChipCount[] {
	const flag = (f: ImpactFlag) => set.impact.filter((n) => n.flags.includes(f)).length;
	const out: ChipCount[] = [
		{ chip: 'changed', label: 'changed', count: buildableRoots(set.roots).length },
		{ chip: 'downstream', label: 'downstream', count: set.impact.length }
	];
	const flags: [ImpactFlag, string][] = [
		['failing', 'failing'],
		['incremental', 'incremental'],
		['untested', 'no tests'],
		['notBuilt', 'not built'],
		['exposure', 'exposures']
	];
	for (const [f, label] of flags) {
		const count = flag(f);
		if (count) out.push({ chip: f, label, count });
	}
	return out;
}

/** "4 changed" for the two set chips, "failing 2" for flags (spec §2.2). */
export const chipText = (c: ChipCount) => (c.chip === 'changed' || c.chip === 'downstream' ? `${c.count} ${c.label}` : `${c.label} ${c.count}`);

/** Within a depth: failing, then incremental, then no tests, then name. */
export function sortImpact(nodes: ImpactNode[]): ImpactNode[] {
	const key = (n: ImpactNode) => [!n.flags.includes('failing'), !n.flags.includes('incremental'), !n.flags.includes('untested')].map(Number);
	return [...nodes].sort((a, b) => {
		const ka = key(a);
		const kb = key(b);
		for (let i = 0; i < ka.length; i++) if (ka[i] !== kb[i]) return ka[i] - kb[i];
		return a.name.localeCompare(b.name);
	});
}

export interface DepthGroup {
	depth: number;
	nodes: ImpactNode[];
	failing: number;
}

export function groupByDepth(nodes: ImpactNode[]): DepthGroup[] {
	const by = new Map<number, ImpactNode[]>();
	for (const n of nodes) by.set(n.depth, [...(by.get(n.depth) ?? []), n]);
	return [...by.entries()]
		.sort(([a], [b]) => a - b)
		.map(([depth, list]) => ({ depth, nodes: sortImpact(list), failing: list.filter((n) => n.flags.includes('failing')).length }));
}

/** "Depth 3: 84 nodes, 1 failing" */
export function depthSummary(g: DepthGroup): string {
	const nodes = `${g.nodes.length} ${g.nodes.length === 1 ? 'node' : 'nodes'}`;
	return `Depth ${g.depth}: ${nodes}${g.failing ? `, ${g.failing} failing` : ''}`;
}

/** The impact nodes a chip keeps; null and 'downstream' keep all, 'changed' none. */
export function filterImpact(nodes: ImpactNode[], chip: Chip | null): ImpactNode[] {
	if (chip === null || chip === 'downstream') return nodes;
	if (chip === 'changed') return [];
	return nodes.filter((n) => n.flags.includes(chip));
}

/** The Changed section shows unless a chip picks downstream nodes only. */
export const showsChanged = (chip: Chip | null) => chip === null || chip === 'changed';

export type Row =
	| { kind: 'heading'; label: string }
	| { kind: 'root'; node: ChangeNode }
	| { kind: 'unmapped'; count: number; open: boolean }
	| { kind: 'file'; status: string; path: string; oldPath: string | null }
	| { kind: 'group'; group: DepthGroup; open: boolean }
	| { kind: 'impact'; node: ImpactNode }
	| CompareRow;

/**
 * The page's list as fixed-height rows, so it can be windowed: the Changed section, the
 * unmapped-files line (and its files when open), then the depth groups. A flag chip opens every
 * group, since it narrows the list. `compare` gives the Compare rows under a changed node.
 */
export function rows(set: ChangeSet, chip: Chip | null, openDepths: ReadonlySet<number>, filesOpen: boolean, compare?: (node: ChangeNode) => CompareRow[]): Row[] {
	const out: Row[] = [];
	if (showsChanged(chip)) {
		out.push({ kind: 'heading', label: 'Changed' });
		for (const node of orderRoots(set.roots)) {
			out.push({ kind: 'root', node });
			if (compare) out.push(...compare(node));
		}
		if (set.unmappedFiles.length) {
			out.push({ kind: 'unmapped', count: set.unmappedFiles.length, open: filesOpen });
			if (filesOpen) for (const f of set.unmappedFiles) out.push({ kind: 'file', status: f.status, path: f.path, oldPath: f.oldPath });
		}
	}
	const impact = filterImpact(set.impact, chip);
	if (impact.length) {
		out.push({ kind: 'heading', label: 'Downstream' });
		const all = chip !== null && chip !== 'downstream' && chip !== 'changed';
		for (const group of groupByDepth(impact)) {
			const open = all || openDepths.has(group.depth);
			out.push({ kind: 'group', group, open });
			if (open) for (const node of group.nodes) out.push({ kind: 'impact', node });
		}
	}
	return out;
}

/** The rows to render for a scroll position: everything up to `threshold` rows, else a window. */
export function windowRange(total: number, scrollTop: number, height: number, rowH: number, threshold = 200, overscan = 10): [number, number] {
	if (total <= threshold) return [0, total];
	const start = Math.max(0, Math.floor(scrollTop / rowH) - overscan);
	const end = Math.min(total, Math.ceil((scrollTop + height) / rowH) + overscan);
	return [start, end];
}

/** The selector list of a build command: the words after -s / --select up to the next flag. */
export function selectorOf(command: string): string {
	const words = command.trim().split(/\s+/);
	const i = words.findIndex((w) => w === '-s' || w === '--select');
	if (i < 0) return '';
	const out: string[] = [];
	for (const w of words.slice(i + 1)) {
		if (w.startsWith('-')) break;
		out.push(w);
	}
	return out.join(' ');
}

/** Lineage of the first root; the other roots ride along as ?roots= (ruling 21). */
export function lineageHref(pid: number, roots: ChangeNode[]): string | null {
	const [first, ...rest] = buildableRoots(roots);
	if (!first) return null;
	const q = new URLSearchParams();
	for (const r of rest) q.append('roots', r.uniqueId);
	const qs = q.toString();
	return nodeHref(pid, first.uniqueId, 'lineage') + (qs ? `&${qs}` : '');
}

const BADGE: Record<ChangeKind, [string, string]> = {
	added: ['A', 'new'],
	modified: ['M', 'modified'],
	deleted: ['D', 'deleted'],
	renamed: ['R', 'renamed'],
	disabled: ['Off', 'disabled']
};
const BASE_WORD: Record<ChangeBaseKind, string> = { uncommitted: 'HEAD', branch: 'merge base', production: 'production manifest', myDev: 'your dev schema' };

/** D8: the badge letters and their tooltip, e.g. "modified vs merge base". */
export const badgeText = (change: ChangeKind) => BADGE[change][0];
export const badgeTitle = (change: ChangeKind, base: ChangeBaseKind) => `${BADGE[change][1]} vs ${BASE_WORD[base]}`;

/** The Tests cell: a status glyph and "4 pass", "1 of 4 fail", "2 of 4 pass", "4 not run" or "no tests". */
export function testsCell(c: TestCounts): { status: string | null; text: string; title: string; muted: boolean } {
	if (!c.total) return { status: null, text: 'no tests', title: 'No data tests attached', muted: true };
	const of = `${c.run} of ${c.total} ${c.total === 1 ? 'test has' : 'tests have'} a local result`;
	if (c.failing) return { status: 'fail', text: `${c.failing} of ${c.total} fail`, title: `${c.failing} failing; ${of}`, muted: false };
	if (!c.run) return { status: 'never', text: `${c.total} not run`, title: 'No local results for these tests yet', muted: true };
	if (c.run < c.total) return { status: 'pass', text: `${c.run} of ${c.total} pass`, title: `${of}; the rest have not run`, muted: false };
	return { status: 'pass', text: `${c.total} pass`, title: 'Every attached test passed in its latest local result', muted: false };
}

/** Production manifest older than this gets the warn glyph. */
export const PROD_WARN_SECS = 24 * 3600;
