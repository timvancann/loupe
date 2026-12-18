// The one app-wide context menu: what is open, and the node menu (run verbs with scope, open,
// copy) shared by lineage nodes, tree items, node links and run results.
import { goto } from '$app/navigation';
import { api, type RunSummary } from './api.ts';
import { app } from './stores/app.svelte.ts';
import { openSql } from './openSql';
import type { DraftKind } from './sqlDraft';
import { nodeHref } from './paths.ts';
import { nodeSelector, scopedCommand, selector, type Scope, type Verb } from './keys.ts';

export interface MenuItem {
	label: string;
	/** muted text on the right: a selector, a shortcut */
	hint?: string;
	run?: () => void;
	/** a submenu */
	items?: MenuItem[];
	/** draw a divider above this item */
	divider?: boolean;
}

export interface OpenMenu {
	x: number;
	y: number;
	items: MenuItem[];
	/** focused again when the menu closes */
	returnFocus: HTMLElement | null;
	/** opened from the keyboard: focus the first item */
	keyboard: boolean;
}

class MenuState {
	open = $state.raw<OpenMenu | null>(null);
}
export const menu = new MenuState();

export function openMenu(x: number, y: number, items: MenuItem[], keyboard = false) {
	const active = document.activeElement;
	menu.open = { x, y, items, keyboard, returnFocus: active instanceof HTMLElement ? active : null };
}

export function closeMenu(restoreFocus = false) {
	const m = menu.open;
	menu.open = null;
	if (restoreFocus) m?.returnFocus?.focus({ preventScroll: true });
}

export interface NodeLike {
	uniqueId: string;
	name: string;
	resourceType: string;
}

const RUNNABLE = ['model', 'seed', 'snapshot', 'source'];
const VERBS: Verb[] = ['build', 'run', 'test'];
const SCOPES: { scope: Scope; label: string }[] = [
	{ scope: 'only', label: 'Only' },
	{ scope: 'upstream', label: 'With upstream' },
	{ scope: 'downstream', label: 'With downstream' },
	{ scope: 'both', label: 'Upstream and downstream' }
];
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

async function copy(text: string) {
	try {
		await navigator.clipboard.writeText(text);
		app.notify(`Copied ${text}`);
	} catch {
		app.notify(text);
	}
}

async function copyRelation(pid: number, n: NodeLike) {
	try {
		const d = await api.getNode(pid, n.uniqueId);
		if (d.relation) await copy(d.relation);
		else app.notify(`${n.name} has no relation`);
	} catch (e) {
		app.error(e);
	}
}

async function queryNode(pid: number, n: NodeLike, kind: DraftKind) {
	try {
		openSql(pid, await api.getNode(pid, n.uniqueId), kind);
	} catch (e) {
		app.error(e);
	}
}

async function openInEditor(pid: number, n: NodeLike) {
	try {
		await api.openInEditor(pid, n.uniqueId);
	} catch (e) {
		app.error(e);
	}
}

/** Build / Run / Test with a scope each, Open, Open in Zed, and the copy actions. */
export function nodeItems(n: NodeLike): MenuItem[] {
	const pid = app.projectId;
	if (pid == null) return [];
	const sel = nodeSelector(n.resourceType, n.name);
	const runs: MenuItem[] = RUNNABLE.includes(n.resourceType)
		? VERBS.map((verb) => ({
				label: cap(verb),
				items: SCOPES.map(({ scope, label }) => ({
					label,
					hint: selector(sel, scope),
					run: () => void app.run(scopedCommand(verb, sel, scope))
				}))
			}))
		: [];
	const rest: MenuItem[] = [
		{ label: 'Open', run: () => void goto(nodeHref(pid, n.uniqueId)) },
		{ label: 'Open in Zed', run: () => void openInEditor(pid, n) },
		{ label: 'Copy name', hint: n.name, run: () => void copy(n.name), divider: true },
		{ label: 'Copy relation', run: () => void copyRelation(pid, n) },
		{ label: 'Copy selector', hint: sel, run: () => void copy(sel) }
	];
	if (runs.length || n.resourceType === 'test') {
		const items: MenuItem[] = [];
		if (runs.length) items.push({ label: 'Select all columns', run: () => void queryNode(pid, n, 'relation') });
		if (['model', 'snapshot', 'test'].includes(n.resourceType))
			items.push({ label: 'Compiled SQL', run: () => void queryNode(pid, n, 'compiled') });
		rest.splice(1, 0, { label: 'Open in SQL', items });
	}
	if (['model', 'snapshot'].includes(n.resourceType)) {
		rest.splice(2, 0, { label: 'Compare with last successful build', run: () => {
			app.comparing = { uniqueId: n.uniqueId, name: n.name };
		} });
	}
	if (runs.length) rest[0] = { ...rest[0], divider: true };
	// picking an action is done with search: close the palette when the menu came from there
	const done = (it: MenuItem): MenuItem => ({
		...it,
		items: it.items?.map(done),
		run: it.run && (() => ((app.paletteOpen = false), it.run!()))
	});
	return [...runs, ...rest].map(done);
}

/** Open the node menu under an element (keyboard: Shift+F10 or the context menu key). */
export function openNodeMenuAt(rect: DOMRect, n: NodeLike) {
	openMenu(rect.left + 8, rect.bottom + 2, nodeItems(n), true);
}

const isMenuKey = (e: KeyboardEvent) => e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10');

/**
 * `use:nodeMenu={node}`: right-click, Shift+F10 or the context menu key opens the node menu.
 * `null` turns it off (for list rows that are not always nodes).
 */
export function nodeMenu(el: HTMLElement, node: NodeLike | null) {
	return itemMenu(el, node, nodeItems);
}

export function runMenu(el: HTMLElement, run: RunSummary | null) {
	return itemMenu(el, run, (r) => {
		if (r.source !== 'local' || !['queued', 'running'].includes(r.status) || app.cancelling[r.id]) return [];
		return [{ label: 'Cancel run', hint: `#${r.id}`, run: () => void app.cancelRun(r) }];
	});
}

function itemMenu<T>(el: HTMLElement, item: T | null, items: (value: T) => MenuItem[]) {
	let n = item;
	function show(e: MouseEvent | KeyboardEvent) {
		if (!n) return;
		const choices = items(n);
		if (!choices.length) return;
		e.preventDefault();
		e.stopPropagation();
		if ('clientX' in e && (e.clientX || e.clientY)) openMenu(e.clientX, e.clientY, choices);
		else {
			const rect = el.getBoundingClientRect();
			openMenu(rect.left + 8, rect.bottom + 2, choices, true);
		}
	}
	const oncontextmenu = (e: MouseEvent) => show(e);
	const onkeydown = (e: KeyboardEvent) => { if (isMenuKey(e)) show(e); };
	el.addEventListener('contextmenu', oncontextmenu);
	el.addEventListener('keydown', onkeydown);
	return {
		update(next: T | null) {
			n = next;
		},
		destroy() {
			el.removeEventListener('contextmenu', oncontextmenu);
			el.removeEventListener('keydown', onkeydown);
		}
	};
}
