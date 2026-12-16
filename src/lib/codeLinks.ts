// Code links (ruling 17): in a model's source, `ref('x')`, `source('a', 'b')` and macro calls
// lead to what they name. Pure: finding the links in a piece of text. The CodeMirror side is in
// codeLinksView.ts.

import type { TreeItem } from './api';

export type LinkKind = 'ref' | 'source' | 'macro';

export interface CodeLink {
	/** offsets in the scanned text */
	start: number;
	end: number;
	uniqueId: string;
	kind: LinkKind;
	/** the name as written */
	name: string;
}

export interface LinkIndex {
	refs: Map<string, string>;
	/** "source_name.table" */
	sources: Map<string, string>;
	/** "name" and "package.name" */
	macros: Map<string, string>;
}

const REF_TYPES = new Set(['model', 'seed', 'snapshot', 'analysis']);
/** The project's own macros win over packages', which win over dbt's own (as dbt resolves them). */
const MACRO_RANK = (folder: string) => (folder.startsWith('Project') ? 0 : folder.startsWith('Packages') ? 1 : 2);

export function linkIndex(tree: TreeItem[]): LinkIndex {
	const refs = new Map<string, string>();
	const sources = new Map<string, string>();
	const macros = new Map<string, string>();
	const macroItems = tree.filter((t) => t.resourceType === 'macro').sort((a, b) => MACRO_RANK(a.folder) - MACRO_RANK(b.folder));
	for (const t of tree) {
		if (REF_TYPES.has(t.resourceType) && !refs.has(t.name)) refs.set(t.name, t.uniqueId);
		if (t.resourceType === 'source') {
			// source.<package>.<source_name>.<table>
			const parts = t.uniqueId.split('.');
			if (parts.length >= 4) sources.set(`${parts[2]}.${parts.slice(3).join('.')}`, t.uniqueId);
		}
	}
	for (const m of macroItems) {
		if (!macros.has(m.name)) macros.set(m.name, m.uniqueId);
		macros.set(`${m.packageName}.${m.name}`, m.uniqueId);
	}
	return { refs, sources, macros };
}

const REF = /\bref\(\s*(['"])([^'"]+)\1(?:\s*,\s*(['"])([^'"]+)\3)?[^)]*\)/g;
const SOURCE = /\bsource\(\s*(['"])([^'"]+)\1\s*,\s*(['"])([^'"]+)\3\s*\)/g;
const CALL = /(?<![\w.])([A-Za-z_]\w*(?:\.[A-Za-z_]\w*)?)\s*\(/g;
const NOT_MACROS = new Set(['ref', 'source', 'config', 'var', 'env_var', 'return']);

/** The links in a piece of Jinja (or a bare ref/source call), in order. Calls to unknown names
 * (SQL functions, Jinja built-ins) are left alone. */
export function scanLinks(text: string, ix: LinkIndex): CodeLink[] {
	const out: CodeLink[] = [];
	for (const m of text.matchAll(REF)) {
		const name = m[4] ?? m[2];
		const uid = ix.refs.get(name);
		if (uid) out.push({ start: m.index, end: m.index + m[0].length, uniqueId: uid, kind: 'ref', name });
	}
	for (const m of text.matchAll(SOURCE)) {
		const name = `${m[2]}.${m[4]}`;
		const uid = ix.sources.get(name);
		if (uid) out.push({ start: m.index, end: m.index + m[0].length, uniqueId: uid, kind: 'source', name });
	}
	const taken = (i: number) => out.some((l) => i >= l.start && i < l.end);
	for (const m of text.matchAll(CALL)) {
		const name = m[1];
		if (NOT_MACROS.has(name) || taken(m.index)) continue;
		const uid = ix.macros.get(name);
		if (uid) out.push({ start: m.index, end: m.index + name.length, uniqueId: uid, kind: 'macro', name });
	}
	return out.sort((a, b) => a.start - b.start);
}

/** What the scanner looks at in a line: Jinja expressions and statements only. A ref() in a
 * comment or string outside `{{ }}`, and SQL functions sharing a dbt macro's name, stay plain. */
export const JINJA = /\{\{.*?\}\}|\{%.*?%\}/g;

/** The links in one line of source: scanLinks over each Jinja block, offsets in the line. */
export function lineLinks(line: string, ix: LinkIndex): CodeLink[] {
	return [...line.matchAll(JINJA)].flatMap((m) => scanLinks(m[0], ix).map((l) => ({ ...l, start: l.start + m.index, end: l.end + m.index })));
}
