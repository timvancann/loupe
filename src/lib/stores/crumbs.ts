// Breadcrumbs after the project switcher. Every crumb leads somewhere: a page (`href`), or the
// sidebar scoped to a folder (`reveal`), for the type and folder crumbs of a resource.

import type { TreeItem } from '#lib/api.ts';
import { changesHref, healthHref, homeHref, lineageHref, macroHref, nodeHref, runHref, runsHref, sqlHref } from '#lib/paths.ts';
import { typePlural } from '#lib/status.ts';
import { macroItem, MACRO_GROUPS } from '#lib/tree.ts';

/** A sidebar view, and within it a type group or folder key (tree.ts); no key shows it whole. */
export interface TreeReveal {
	view: 'resources' | 'macros';
	key: string | null;
	/** "models / marts", for the sidebar's scope line */
	label: string;
}

export interface Crumb {
	label: string;
	href?: string;
	reveal?: TreeReveal;
}

/** Type and folder crumbs, each revealing its folder, then the item itself. */
function folderCrumbs(view: TreeReveal['view'], type: string, typeLabel: string, folder: string): Crumb[] {
	const out: Crumb[] = [{ label: typeLabel, reveal: { view, key: type, label: typeLabel } }];
	let path = '';
	let label = typeLabel;
	for (const seg of folder.split('/').filter(Boolean)) {
		path = path ? `${path}/${seg}` : seg;
		label = `${label} / ${seg}`;
		out.push({ label: seg, reveal: { view, key: `${type}/${path}`, label } });
	}
	return out;
}

/** "models / marts / fct_orders" for a resource page. */
export function nodeCrumbs(pid: number, it: Pick<TreeItem, 'uniqueId' | 'name' | 'resourceType' | 'folder'>): Crumb[] {
	return [
		...folderCrumbs('resources', it.resourceType, typePlural(it.resourceType).toLowerCase(), it.folder),
		{ label: it.name, href: nodeHref(pid, it.uniqueId) }
	];
}

/** "Macros / Packages / dbt_utils / star" for a macro page, named as the sidebar names them. */
export function macroCrumbs(pid: number, it: TreeItem): Crumb[] {
	const m = macroItem(it);
	const group = MACRO_GROUPS[m.resourceType] ?? m.resourceType;
	return [
		{ label: 'Macros', reveal: { view: 'macros', key: null, label: 'Macros' } },
		...folderCrumbs('macros', m.resourceType, group, m.folder),
		{ label: it.name, href: macroHref(pid, it.uniqueId) }
	];
}

/** The run page: "Runs / Run #12". */
export const runCrumbs = (pid: number, runId: number): Crumb[] => [{ label: `Run #${runId}`, href: runHref(pid, runId) }];

/** A section page's own crumb alone ("SQL" on the SQL page): the active tab already says it. */
export const onlySelf = (crumbs: Crumb[], pathname: string) => crumbs.length === 1 && crumbs[0].href === pathname;

const SECTIONS: [string, string, (pid: number) => string][] = [
	['runs', 'Runs', runsHref],
	['sql', 'SQL', (pid) => sqlHref(pid)],
	['changes', 'Changes', changesHref],
	['health', 'Health', (pid) => healthHref(pid)],
	['lineage', 'Lineage', (pid) => lineageHref(pid)]
];

/** The crumbs to show: the section page's own crumb (Runs, SQL, Changes, Health) leads, then the
 * page's crumbs; the project home is "Overview". */
export function fullCrumbs(pathname: string, pid: number, crumbs: Crumb[]): Crumb[] {
	const base = homeHref(pid);
	if (pathname === base) return [{ label: 'Overview', href: base }];
	const section = SECTIONS.find(([seg]) => pathname === `${base}/${seg}` || pathname.startsWith(`${base}/${seg}/`));
	return section ? [{ label: section[1], href: section[2](pid) }, ...crumbs] : crumbs;
}

/** True when an item sits in the revealed folder (or is the folder's own type). */
export function inReveal(r: TreeReveal, ancestorKeys: string[]): boolean {
	return r.key == null || ancestorKeys.includes(r.key);
}
