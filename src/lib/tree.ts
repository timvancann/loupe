// Sidebar tree: resources by type, then nested folders ("l1/azure/costmanagement" becomes
// l1 > azure > costmanagement). Expansion keys are `${type}` for a type group and
// `${type}/${folder path}` for a folder.

import type { TreeItem } from './api';
import { statusKind, TYPE_ORDER } from './status';

export interface FolderNode {
	name: string;
	/** Full folder path inside the resource path, "" for the type root. */
	path: string;
	key: string;
	folders: FolderNode[];
	items: TreeItem[];
	/** Resources in this folder and below. */
	count: number;
	/** The worst problem below: 'error' over 'warn' over 'stale'; null when all is well. */
	status: ProblemStatus | null;
}

export type ProblemStatus = 'error' | 'warn' | 'skipped' | 'stale';
const PROBLEM_RANK: Record<ProblemStatus, number> = { stale: 1, skipped: 2, warn: 3, error: 4 };

/** A status as a problem worth rolling up (fail counts as error), or null. Skipped counts: dbt
 * skips a node because something upstream of it errored, so it did not build either. */
export function problemOf(status: string | null | undefined): ProblemStatus | null {
	const k = statusKind(status);
	return k === 'error' || k === 'warn' || k === 'skipped' || k === 'stale' ? k : null;
}

/** The worse of two problems. */
export function worse(a: ProblemStatus | null, b: ProblemStatus | null): ProblemStatus | null {
	if (!a) return b;
	if (!b) return a;
	return PROBLEM_RANK[b] > PROBLEM_RANK[a] ? b : a;
}

export interface TypeGroup {
	type: string;
	root: FolderNode;
}

const folderNode = (type: string, name: string, path: string): FolderNode => ({
	name,
	path,
	key: path ? `${type}/${path}` : type,
	folders: [],
	items: [],
	count: 0,
	status: null
});

/** Groups items by type and nests their folders. With a filter only matching items (and the
 * folders holding them) are kept; with `onlyProblems` only items in error, warn or stale.
 * Tests are left out. Each folder and type root carries the worst status below it. */
export function buildTree(items: TreeItem[], filter = '', order: string[] = TYPE_ORDER, onlyProblems = false): TypeGroup[] {
	const f = filter.trim().toLowerCase();
	const roots = new Map<string, FolderNode>();
	for (const it of items) {
		if (it.resourceType === 'test' || it.resourceType === 'unit_test' || it.resourceType === 'macro') continue;
		if (f && !it.name.toLowerCase().includes(f)) continue;
		const problem = problemOf(it.status);
		if (onlyProblems && !problem) continue;
		let root = roots.get(it.resourceType);
		if (!root) roots.set(it.resourceType, (root = folderNode(it.resourceType, '', '')));
		let node = root;
		node.count++;
		node.status = worse(node.status, problem);
		let path = '';
		for (const seg of it.folder.split('/').filter(Boolean)) {
			path = path ? `${path}/${seg}` : seg;
			let next = node.folders.find((c) => c.name === seg);
			if (!next) node.folders.push((next = folderNode(it.resourceType, seg, path)));
			node = next;
			node.count++;
			node.status = worse(node.status, problem);
		}
		node.items.push(it);
	}
	const sort = (n: FolderNode) => {
		n.folders.sort((a, b) => a.name.localeCompare(b.name));
		n.items.sort((a, b) => a.name.localeCompare(b.name));
		n.folders.forEach(sort);
	};
	roots.forEach(sort);
	const rank = (t: string) => order.indexOf(t) + 1 || 99;
	return [...roots.entries()]
		.sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
		.map(([type, root]) => ({ type, root }));
}

/** Macro groups: the project's own, installed packages', dbt's built-in ones. */
export const MACRO_GROUPS: Record<string, string> = {
	'macro:Project': 'Project',
	'macro:Packages': 'Packages',
	'macro:dbt': 'dbt built-in'
};

/** A macro as the macro tree sees it: its group as the type, the rest of its folder below it
 * (the backend's folder is "Project/...", "Packages/<package>/..." or "dbt/<package>/..."). */
export function macroItem(it: TreeItem): TreeItem {
	const [root, ...rest] = it.folder.split('/');
	return { ...it, resourceType: `macro:${root}`, folder: rest.join('/') };
}

/** The macro sidebar: macros grouped by whose they are, then package and folder. */
export function buildMacroTree(items: TreeItem[], filter = ''): TypeGroup[] {
	const macros = items.filter((t) => t.resourceType === 'macro').map(macroItem);
	return buildTree(macros, filter, Object.keys(MACRO_GROUPS));
}

/** Every expansion key in the tree (types and folders), for expand all. */
export function allKeys(groups: TypeGroup[]): string[] {
	const out: string[] = [];
	const walk = (n: FolderNode) => {
		out.push(n.key);
		n.folders.forEach(walk);
	};
	groups.forEach((g) => walk(g.root));
	return out;
}

/** The type root or folder with this expansion key, if the tree has it. */
export function findFolder(groups: TypeGroup[], key: string): { type: string; node: FolderNode } | null {
	for (const g of groups) {
		if (key === g.type) return { type: g.type, node: g.root };
		if (!key.startsWith(`${g.type}/`)) continue;
		let node: FolderNode | undefined = g.root;
		for (const seg of key.slice(g.type.length + 1).split('/')) {
			node = node.folders.find((f) => f.name === seg);
			if (!node) return null;
		}
		return { type: g.type, node };
	}
	return null;
}

/** The type key and every folder key above an item, to reveal it. */
export function ancestorKeys(it: TreeItem): string[] {
	const out = [it.resourceType];
	let path = '';
	for (const seg of it.folder.split('/').filter(Boolean)) {
		path = path ? `${path}/${seg}` : seg;
		out.push(`${it.resourceType}/${path}`);
	}
	return out;
}
