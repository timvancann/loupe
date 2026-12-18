// CodeMirror 6 setup: a read-only SQL/Jinja viewer and the SQL console editor with ref()/source()
// and column completion. Colours come from CSS variables, so both themes follow the OS.

import { autocompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { sql, StandardSQL } from '@codemirror/lang-sql';
import { yaml } from '@codemirror/lang-yaml';
import { bracketMatching, HighlightStyle, indentOnInput, syntaxHighlighting } from '@codemirror/language';
import { EditorState, type Extension } from '@codemirror/state';
import { drawSelection, EditorView, highlightActiveLine, keymap, lineNumbers, placeholder } from '@codemirror/view';
import { tags as t } from '@lezer/highlight';
import type { RefName } from './api';
import { atColumnSlot, columnsAfter, queryColumns } from './sqlComplete';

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

/** ref('…') / source('…') completion, plus bare model names that expand to {{ ref('name') }}. */
export function refCompletion(refs: () => RefName[]) {
	return (ctx: CompletionContext): CompletionResult | null => {
		const inCall = ctx.matchBefore(/\b(ref|source)\(\s*['"][\w.]*$/);
		if (inCall) {
			const kind = inCall.text.startsWith('ref') ? 'ref' : 'source';
			const from = inCall.from + inCall.text.search(/['"]/) + 1;
			const quote = inCall.text.charAt(from - inCall.from - 1);
			const options: Completion[] = refs()
				.filter((r) => r.kind === kind)
				.map((r) => ({
					label: r.name,
					type: kind === 'ref' ? 'class' : 'namespace',
					apply: kind === 'source' ? r.name.split('.').join(`${quote}, ${quote}`) : r.name
				}));
			return { from, options, validFor: /^[\w.]*$/ };
		}
		const word = ctx.matchBefore(/\w*/);
		if (!word) return null;
		// after `alias.` only columns fit (columnCompletion)
		if (ctx.state.sliceDoc(word.from - 1, word.from) === '.') return null;
		const doc = ctx.state.doc.toString();
		const columns = queryColumns(doc, refs()).map(
			// the type as the hint (the table shows in the info, when there is one)
			(c): Completion => ({ label: c.column, detail: c.dataType?.toLowerCase() ?? '', info: c.table, type: 'property' })
		);
		if (word.from === word.to && !ctx.explicit) {
			// nothing typed yet: offer the query's columns where a column goes (after `where `)
			if (!columns.length || !atColumnSlot(ctx.state.sliceDoc(Math.max(0, word.from - 40), word.from))) return null;
			return { from: word.from, options: columns, validFor: /^\w*$/ };
		}
		const options: Completion[] = refs().map((r) => {
			const parts = r.name.split('.');
			return {
				label: r.name,
				detail: r.kind,
				type: r.kind === 'ref' ? 'class' : 'namespace',
				apply: r.kind === 'ref' ? `{{ ref('${r.name}') }}` : `{{ source('${parts[0]}', '${parts.slice(1).join('.')}') }}`
			};
		});
		// the columns of the tables the query already reads: first where a column goes, else
		// below the models
		const slot = atColumnSlot(ctx.state.sliceDoc(Math.max(0, word.from - 40), word.from));
		for (const c of columns) options.push({ ...c, boost: slot ? 1 : -1 });
		return { from: word.from, options, validFor: /^\w*$/ };
	};
}

/** Columns after `alias.` or `model_name.`, from the index columns of that ref() or source(). */
export function columnCompletion(refs: () => RefName[]) {
	return (ctx: CompletionContext): CompletionResult | null => {
		const m = ctx.matchBefore(/\b([A-Za-z_]\w*)\.\w*$/);
		if (!m) return null;
		const qualifier = m.text.slice(0, m.text.indexOf('.'));
		const found = columnsAfter(qualifier, ctx.state.doc.toString(), refs());
		if (!found) return null;
		return {
			from: m.from + qualifier.length + 1,
			options: found.columns.map((c) => ({ label: c.name, detail: c.dataType?.toLowerCase() ?? '', type: 'property' })),
			validFor: /^\w*$/
		};
	};
}

export function editorExtensions(opts: { refs: () => RefName[]; onRun: () => void; onChange: (doc: string) => void; placeholder?: string }): Extension[] {
	return [
		...base,
		history(),
		drawSelection(),
		highlightActiveLine(),
		indentOnInput(),
		bracketMatching(),
		autocompletion({ override: [refCompletion(opts.refs), columnCompletion(opts.refs)], icons: false }),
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
