// Every key binding in loupe (UX doc §1 Keys, ruling 10). BINDINGS is the single source of truth:
// matchKey reads it, the `?` overlay lists it, the search palette offers its actions with their
// keys, and the app menu can build its items from `id`, `label`, `menu` and `accelerator`.
//
// The model-page run keys are a two-step chord: b / r / t opens the scope picker, then
// u (upstream), o (only), d (downstream) or Enter (only) picks the scope; Escape cancels.
// Bindings without an `action` are handled by their page (lists, Changes, lineage); they are
// here so the overlay can show them.

import type { ChangeBaseKind } from './api';
import { BASE_KINDS } from './changes';

export type Verb = 'build' | 'run' | 'test';
export type Scope = 'upstream' | 'only' | 'downstream' | 'both';

export type Action =
	| { type: 'settings' }
	| { type: 'search' }
	| { type: 'commandMode' }
	| { type: 'focusCommand' }
	| { type: 'cancelRun' }
	| { type: 'back' }
	| { type: 'forward' }
	| { type: 'switchProject' }
	| { type: 'toggleSidebar' }
	| { type: 'toggleDrawer' }
	| { type: 'shortcuts' }
	| { type: 'rerun' }
	| { type: 'changesBase'; kind: ChangeBaseKind }
	| { type: 'tab'; index: number }
	| { type: 'pickScope'; verb: Verb }
	| { type: 'runScoped'; verb: Verb; scope: Scope }
	| { type: 'cancelScope' }
	| { type: 'openEditor' }
	| { type: 'copyRelation' }
	| { type: 'codeView'; view: 'source' | 'compiled' };

/** One key press. `mod` is Cmd on macOS and Ctrl elsewhere. Letters and digits never match
 * with Shift held unless `shift` is set; symbols (`?`, `>`) ignore Shift, which typing them needs. */
export interface Chord {
	key: string;
	mod?: boolean;
	shift?: boolean;
}

/**
 * Where a binding is live:
 * - `global`: everywhere, also while typing (only for chords with `mod`);
 * - `page`: anywhere outside a text field;
 * - `tabs`: on a page with numbered tabs (model, run);
 * - `model`: on a model page; `codeTab`: on its Code tab;
 * - `scope`: while a run verb waits for its scope;
 * - `local`: handled by the page named in the group, listed for the overlay only.
 */
export type When = 'global' | 'page' | 'tabs' | 'model' | 'codeTab' | 'scope' | 'local';

export type BindingGroup = 'Everywhere' | 'Model page' | 'Run page' | 'Runs list' | 'SQL' | 'Changes' | 'Health' | 'Lineage';

export interface Binding {
	/** Stable id, also the app menu item id. */
	id: string;
	label: string;
	group: BindingGroup;
	when: When;
	/** Any of these chords triggers it. */
	chords: Chord[];
	/** Overrides the keys shown for the chords, e.g. "1 to 9"; for a binding with no chords, where
	 * to find it ("Run menu"). */
	display?: string;
	/** What it does: a fixed action, or one built from the key pressed. None for `local`. */
	action?: Action | ((key: string) => Action);
	/** The app menu this belongs in, when it belongs in one. */
	menu?: 'loupe' | 'File' | 'View' | 'Go' | 'Run' | 'Help';
}

const VERB_KEYS: [string, Verb][] = [
	['b', 'build'],
	['r', 'run'],
	['t', 'test']
];
const SCOPE_KEYS: [string[], Scope][] = [
	[['u'], 'upstream'],
	[['o', 'Enter'], 'only'],
	[['d'], 'downstream']
];
const DIGITS = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];

export const BINDINGS: readonly Binding[] = [
	// Everywhere
	{ id: 'settings', label: 'Settings…', group: 'Everywhere', when: 'global', chords: [{ key: ',', mod: true }], action: { type: 'settings' }, menu: 'loupe' },
	{ id: 'search', label: 'Search', group: 'Everywhere', when: 'global', chords: [{ key: 'k', mod: true }], action: { type: 'search' }, menu: 'Go' },
	{ id: 'search-slash', label: 'Search', group: 'Everywhere', when: 'page', chords: [{ key: '/' }], action: { type: 'search' } },
	{ id: 'command-mode', label: 'Run a dbt command from search', group: 'Everywhere', when: 'page', chords: [{ key: '>' }], action: { type: 'commandMode' } },
	{ id: 'focus-command', label: 'Focus the command bar', group: 'Everywhere', when: 'global', chords: [{ key: 'e', mod: true }], action: { type: 'focusCommand' }, menu: 'Run' },
	{ id: 'cancel-run', label: 'Cancel the run', group: 'Everywhere', when: 'global', chords: [{ key: '.', mod: true }], action: { type: 'cancelRun' }, menu: 'Run' },
	// No key of its own: a menu and palette command.
	{ id: 'rerun', label: 'Rerun the last command', group: 'Everywhere', when: 'global', chords: [], action: { type: 'rerun' }, menu: 'Run' },
	{ id: 'back', label: 'Back', group: 'Everywhere', when: 'global', chords: [{ key: '[', mod: true }], action: { type: 'back' }, menu: 'Go' },
	{ id: 'forward', label: 'Forward', group: 'Everywhere', when: 'global', chords: [{ key: ']', mod: true }], action: { type: 'forward' }, menu: 'Go' },
	{ id: 'switch-project', label: 'Switch project', group: 'Everywhere', when: 'global', chords: [{ key: 'o', mod: true, shift: true }], action: { type: 'switchProject' }, menu: 'File' },
	{ id: 'toggle-sidebar', label: 'Show or hide the sidebar', group: 'Everywhere', when: 'global', chords: [{ key: 'b', mod: true }], action: { type: 'toggleSidebar' }, menu: 'View' },
	{ id: 'toggle-live', label: 'Show or hide the Live drawer', group: 'Everywhere', when: 'global', chords: [{ key: 'j', mod: true }], action: { type: 'toggleDrawer' }, menu: 'View' },
	{ id: 'shortcuts', label: 'Keyboard shortcuts', group: 'Everywhere', when: 'page', chords: [{ key: '?' }], action: { type: 'shortcuts' }, menu: 'Help' },
	// Pages with tabs
	{ id: 'model-tab', label: 'Switch tab', group: 'Model page', when: 'tabs', chords: DIGITS.slice(0, 5).map((key) => ({ key })), display: '1 to 5', action: (key) => ({ type: 'tab', index: Number(key) - 1 }) },
	{ id: 'run-tab', label: 'Switch tab (Timeline, Results, Log, Compare)', group: 'Run page', when: 'tabs', chords: DIGITS.slice(0, 4).map((key) => ({ key })), display: '1 to 4', action: (key) => ({ type: 'tab', index: Number(key) - 1 }) },
	// Model page. The Code tab's s / c come before the page's c, which they override there.
	{ id: 'code-source', label: 'Code tab: show the source', group: 'Model page', when: 'codeTab', chords: [{ key: 's' }], action: { type: 'codeView', view: 'source' } },
	{ id: 'code-compiled', label: 'Code tab: show the compiled SQL', group: 'Model page', when: 'codeTab', chords: [{ key: 'c' }], display: 'C (Code tab)', action: { type: 'codeView', view: 'compiled' } },
	...VERB_KEYS.map(([key, verb]): Binding => ({
		id: `pick-${verb}`,
		label: `${verb[0].toUpperCase()}${verb.slice(1)}, then pick the scope`,
		group: 'Model page',
		when: 'model',
		chords: [{ key }],
		action: { type: 'pickScope', verb }
	})),
	...SCOPE_KEYS.map(([keys, scope]): Binding => ({
		id: `scope-${scope}`,
		label: `Scope: ${scope}`,
		group: 'Model page',
		when: 'scope',
		chords: keys.map((key) => ({ key }))
	})),
	{ id: 'scope-cancel', label: 'Cancel the scope pick', group: 'Model page', when: 'scope', chords: [{ key: 'Escape' }], action: { type: 'cancelScope' } },
	{ id: 'open-editor', label: 'Open in the editor', group: 'Model page', when: 'model', chords: [{ key: 'e' }], action: { type: 'openEditor' } },
	{ id: 'copy-relation', label: 'Copy the relation name', group: 'Model page', when: 'model', chords: [{ key: 'c' }], display: 'C (other tabs)', action: { type: 'copyRelation' } },
	// Handled by their pages
	{ id: 'list-move', label: 'Move through the list', group: 'Runs list', when: 'local', chords: [{ key: 'ArrowUp' }, { key: 'ArrowDown' }] },
	{ id: 'list-open', label: 'Open the run', group: 'Runs list', when: 'local', chords: [{ key: 'Enter' }] },
	{ id: 'list-rerun', label: 'Rerun a local run', group: 'Runs list', when: 'local', chords: [{ key: 'r', shift: true }] },
	// The SQL workbench: its editor and result table handle these.
	{ id: 'sql-run', label: 'Run the query', group: 'SQL', when: 'local', chords: [{ key: 'Enter', mod: true }] },
	{ id: 'sql-cancel', label: 'Cancel the query, or clear the cell selection', group: 'SQL', when: 'local', chords: [{ key: 'Escape' }] },
	{ id: 'sql-copy', label: 'Copy the selected cells as TSV', group: 'SQL', when: 'local', chords: [{ key: 'c', mod: true }] },
	{ id: 'sql-copy-header', label: 'Copy the selected cells with their header', group: 'SQL', when: 'local', chords: [{ key: 'c', mod: true, shift: true }] },
	// The Changes page handles the keys itself; the menu item opens Changes on that base.
	...BASE_KINDS.map(
		(b): Binding => ({
			id: `changes-${b.slug}`,
			label: `Changes against ${b.label}`,
			group: 'Changes',
			when: 'local',
			chords: [{ key: b.key }],
			action: { type: 'changesBase', kind: b.kind },
			menu: 'Go'
		})
	),
	{ id: 'changes-refresh', label: 'Refresh', group: 'Changes', when: 'local', chords: [{ key: 'r' }] },
	{ id: 'changes-build', label: 'Build outstanding changes', group: 'Changes', when: 'local', chords: [{ key: 'b' }] },
	{ id: 'changes-build-impacted', label: 'Build impacted', group: 'Changes', when: 'local', chords: [{ key: 'b', shift: true }] },
	{ id: 'changes-copy', label: 'Copy selector', group: 'Changes', when: 'local', chords: [{ key: 'c' }] },
	{ id: 'changes-lineage', label: 'Show in lineage', group: 'Changes', when: 'local', chords: [{ key: 'l' }] },
	{ id: 'health-move', label: 'Move through the checks', group: 'Health', when: 'local', chords: [{ key: 'ArrowUp' }, { key: 'ArrowDown' }] },
	{ id: 'health-open', label: 'Jump to the check', group: 'Health', when: 'local', chords: [{ key: 'Enter' }] },
	{ id: 'health-run', label: 'Run the check', group: 'Health', when: 'local', chords: [{ key: 'r' }] },
	{ id: 'lineage-walk', label: 'Walk the graph', group: 'Lineage', when: 'local', chords: ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].map((key) => ({ key })), display: 'Arrow keys' },
	{ id: 'lineage-open', label: 'Open the node', group: 'Lineage', when: 'local', chords: [{ key: 'Enter' }] },
	{ id: 'lineage-card', label: 'Show its summary', group: 'Lineage', when: 'local', chords: [{ key: ' ' }] }
];

export interface KeyLike {
	key: string;
	metaKey?: boolean;
	ctrlKey?: boolean;
	shiftKey?: boolean;
	altKey?: boolean;
}

export interface KeyContext {
	/** Focus is in a text field or editor: single-letter keys are typing, not shortcuts. */
	inInput: boolean;
	/** On a model page. */
	model: boolean;
	/** The page has numbered tabs (model and run pages); defaults to `model`. */
	tabs?: boolean;
	/** On the model page's Code tab, where s / c switch source and compiled. */
	codeTab?: boolean;
	/** A run verb is waiting for its scope. */
	pending: Verb | null;
	/** Use Ctrl instead of Cmd (non-mac). */
	ctrlIsMod?: boolean;
}

const plainKey = (k: string) => (k.length === 1 ? k.toLowerCase() : k);
const shiftSensitive = (k: string) => /^[a-z0-9]$/i.test(k);

function chordMatches(c: Chord, e: KeyLike, mod: boolean): boolean {
	if (!!c.mod !== mod) return false;
	if (plainKey(c.key) !== plainKey(e.key)) return false;
	if (c.mod || shiftSensitive(c.key)) return !!c.shift === !!e.shiftKey;
	return true;
}

function live(when: When, ctx: KeyContext): boolean {
	switch (when) {
		case 'page':
			return true;
		case 'tabs':
			return ctx.tabs ?? ctx.model;
		case 'model':
			return ctx.model;
		case 'codeTab':
			return ctx.model && !!ctx.codeTab;
		default:
			return false;
	}
}

function actionOf(b: Binding, key: string): Action | null {
	if (!b.action) return null;
	return typeof b.action === 'function' ? b.action(key) : b.action;
}

/** The action for a key press in a context, or null. */
export function matchKey(e: KeyLike, ctx: KeyContext): Action | null {
	const mod = ctx.ctrlIsMod ? !!e.ctrlKey : !!e.metaKey;

	if (mod && !e.altKey) {
		const b = BINDINGS.find((b) => b.when === 'global' && b.chords.some((c) => chordMatches(c, e, true)));
		return b ? actionOf(b, e.key) : null;
	}
	if (e.metaKey || e.ctrlKey || e.altKey || ctx.inInput) return null;

	if (ctx.pending) {
		const k = plainKey(e.key);
		const pick = SCOPE_KEYS.find(([keys]) => keys.includes(k));
		return pick ? { type: 'runScoped', verb: ctx.pending, scope: pick[1] } : { type: 'cancelScope' };
	}

	for (const b of BINDINGS) {
		if (!live(b.when, ctx)) continue;
		const c = b.chords.find((c) => chordMatches(c, e, false));
		if (c) return actionOf(b, c.key);
	}
	return null;
}

/** Readable keys of a chord: "Cmd Shift O" on macOS, "Ctrl Shift O" elsewhere. */
export function chordKeys(c: Chord, isMac = true): string[] {
	const names: Record<string, string> = { ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', ' ': 'Space', Escape: 'Esc' };
	const out: string[] = [];
	if (c.mod) out.push(isMac ? 'Cmd' : 'Ctrl');
	if (c.shift) out.push('Shift');
	out.push(names[c.key] ?? (c.key.length === 1 ? c.key.toUpperCase() : c.key));
	return out;
}

/** The keys to show for a binding: one key list per chord, or its `display` text. */
export function bindingKeys(b: Binding, isMac = true): string[][] {
	return b.display ? [[b.display]] : b.chords.map((c) => chordKeys(c, isMac));
}

/** True on macOS, where the modifier is Cmd; elsewhere it is Ctrl. */
export const isMacPlatform = () => typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

/** The first key list of a binding as text, e.g. "Cmd J" (or "Ctrl J" off macOS), for titles. */
export function keysText(id: string, isMac = isMacPlatform()): string {
	const b = BINDINGS.find((b) => b.id === id);
	return b ? (bindingKeys(b, isMac)[0] ?? []).join(' ') : '';
}

/** A Tauri menu accelerator for the binding's first chord, e.g. "CmdOrCtrl+Shift+O"; null when
 * the binding has no modifier (a plain key in the menu would steal typing). */
export function accelerator(b: Binding): string | null {
	const c = b.chords[0];
	if (!c?.mod) return null;
	return ['CmdOrCtrl', ...(c.shift ? ['Shift'] : []), c.key.length === 1 ? c.key.toUpperCase() : c.key].join('+');
}

/** Bindings grouped for the shortcuts overlay, in BINDINGS order. Bindings that repeat another's
 * label in the same group (the `/` search next to Cmd K) are merged into one row. */
export function bindingGroups(): { group: BindingGroup; rows: { label: string; bindings: Binding[] }[] }[] {
	const out: { group: BindingGroup; rows: { label: string; bindings: Binding[] }[] }[] = [];
	for (const b of BINDINGS) {
		let g = out.find((g) => g.group === b.group);
		if (!g) out.push((g = { group: b.group, rows: [] }));
		const row = g.rows.find((r) => r.label === b.label);
		if (row) row.bindings.push(b);
		else g.rows.push({ label: b.label, bindings: [b] });
	}
	return out;
}

/** Bindings the palette offers as commands: fixed actions that make sense from anywhere. */
export function paletteBindings(): Binding[] {
	const skip = new Set(['search', 'commandMode', 'cancelScope']);
	const seen = new Set<string>();
	return BINDINGS.filter((b) => {
		const a = b.action;
		if (!a || typeof a === 'function' || skip.has(a.type) || (b.when !== 'global' && b.when !== 'page')) return false;
		if (seen.has(a.type)) return false;
		seen.add(a.type);
		return true;
	});
}

/** dbt selector for a scope: +name, name, name+, +name+. */
export function selector(name: string, scope: Scope): string {
	return scope === 'upstream' ? `+${name}` : scope === 'downstream' ? `${name}+` : scope === 'both' ? `+${name}+` : name;
}

/** The selector name of a node: `source:<name>` for sources, the plain name otherwise. */
export function nodeSelector(resourceType: string, name: string): string {
	return resourceType === 'source' ? `source:${name}` : name;
}

export function scopedCommand(verb: Verb, name: string, scope: Scope): string {
	return `${verb} -s ${selector(name, scope)}`;
}

/** True when the event target is a text input, textarea, select or contenteditable (CodeMirror). */
export function isTypingTarget(t: EventTarget | null): boolean {
	if (!t || typeof (t as HTMLElement).tagName !== 'string') return false;
	const el = t as HTMLElement;
	const tag = el.tagName;
	if (tag === 'TEXTAREA' || tag === 'SELECT') return true;
	if (tag === 'INPUT') {
		const type = (el as HTMLInputElement).type;
		return !['checkbox', 'radio', 'button', 'submit', 'range'].includes(type);
	}
	return el.isContentEditable;
}

// Page-level list shortcuts must leave focused controls and dialogs to the browser.
export function listShortcut(e: KeyboardEvent): boolean {
	if (e.defaultPrevented || e.isComposing || e.metaKey || e.ctrlKey || e.altKey) return false;
	const tag = (e.target as HTMLElement | null)?.tagName;
	return tag === 'BODY' || tag === 'HTML';
}
