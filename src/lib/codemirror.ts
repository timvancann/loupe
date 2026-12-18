// CodeMirror 6 setup: a read-only SQL/Jinja viewer and the SQL console editor with ref()/source()
// and column completion. Colours come from CSS variables, so both themes follow the OS.

import { autocompletion } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { sql, StandardSQL } from '@codemirror/lang-sql';
import { yaml } from '@codemirror/lang-yaml';
import { bracketMatching, HighlightStyle, indentOnInput, syntaxHighlighting } from '@codemirror/language';
import { EditorState, type Extension } from '@codemirror/state';
import { drawSelection, EditorView, highlightActiveLine, keymap, lineNumbers, placeholder } from '@codemirror/view';
import { tags as t } from '@lezer/highlight';
import type { RefName } from './api';
import { dialectFor, sqlSuggestions } from './sqlSuggestions';

const theme = EditorView.theme({
	'&': { color: 'var(--text)', backgroundColor: 'transparent', fontSize: '12px', height: '100%' },
	'.cm-scroller': { fontFamily: 'var(--font-mono)', lineHeight: '1.6' },
	'.cm-content': { caretColor: 'var(--text)', padding: '8px 0' },
	'.cm-gutters': { backgroundColor: 'transparent', color: 'var(--muted)', border: 'none', paddingLeft: '4px' },
	'.cm-lineNumbers .cm-gutterElement': { minWidth: '28px', paddingRight: '12px' },
	'.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--raised) 60%, transparent)' },
	'&.cm-focused': { outline: 'none' },
	'.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': {
		backgroundColor: 'color-mix(in srgb, var(--accent) 25%, transparent) !important'
	},
	'.cm-cursor': { borderLeftColor: 'var(--text)' },
	'.cm-tooltip': { backgroundColor: 'var(--surface)', border: '1px solid var(--border)', borderRadius: '4px' },
	'.cm-tooltip-autocomplete > ul > li': { fontFamily: 'var(--font-mono)', fontSize: '12px', padding: '2px 8px' },
	'.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--raised)', color: 'var(--text)', fontWeight: '600' },
	'.cm-completionDetail': { color: 'var(--muted)', fontStyle: 'normal', marginLeft: '8px' },
	'.cm-placeholder': { color: 'var(--muted)' }
});

const highlight = HighlightStyle.define([
	{ tag: [t.keyword, t.operatorKeyword], color: 'var(--accent)', fontWeight: '600' },
	{ tag: [t.string, t.special(t.string)], color: 'var(--ok)' },
	{ tag: [t.number, t.bool, t.null], color: 'var(--cat-3)' },
	{ tag: [t.comment, t.lineComment, t.blockComment], color: 'var(--muted)', fontStyle: 'italic' },
	{ tag: [t.typeName, t.standard(t.name)], color: 'var(--cat-2)' },
	{ tag: [t.brace, t.paren, t.punctuation], color: 'var(--muted)' },
	{ tag: [t.propertyName, t.definition(t.propertyName)], color: 'var(--accent)' }
]);

const base: Extension[] = [theme, syntaxHighlighting(highlight), sql({ dialect: StandardSQL }), lineNumbers()];

export function viewerExtensions(lang: 'sql' | 'yaml' = 'sql'): Extension[] {
	return [
		...(lang === 'yaml' ? [theme, syntaxHighlighting(highlight), lineNumbers(), yaml()] : base),
		EditorState.readOnly.of(true),
		EditorView.editable.of(false),
		EditorView.contentAttributes.of({ tabindex: '0', role: 'textbox', 'aria-readonly': 'true' })
	];
}

export function dialectExtensions(adapter: string, refs: () => RefName[]): Extension[] {
	return [
		sql({ dialect: dialectFor(adapter) }),
		autocompletion({ override: [sqlSuggestions(refs, adapter)], icons: false })
	];
}

export function editorExtensions(opts: { dialect: Extension; onRun: () => void; onChange: (doc: string) => void; placeholder?: string }): Extension[] {
	return [
		theme, syntaxHighlighting(highlight), opts.dialect, lineNumbers(),
		history(),
		drawSelection(),
		highlightActiveLine(),
		indentOnInput(),
		bracketMatching(),
		keymap.of([
			{ key: 'Mod-Enter', run: () => (opts.onRun(), true) },
			...defaultKeymap,
			...historyKeymap,
			indentWithTab
		]),
		placeholder(opts.placeholder ?? ''),
		EditorView.updateListener.of((u) => {
			if (u.docChanged) opts.onChange(u.state.doc.toString());
		})
	];
}

export { EditorState, EditorView };
