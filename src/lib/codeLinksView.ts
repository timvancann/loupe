// The CodeMirror side of code links (ruling 17): a mark decoration underlines every link
// codeLinks.ts finds inside a Jinja block (the same matching as `lineLinks`). Cmd-click on one
// opens it; a plain single click opens it too, but a double click or a drag selects instead.

import type { Extension } from '@codemirror/state';
import { Decoration, EditorView, MatchDecorator, ViewPlugin, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { JINJA, scanLinks, type LinkIndex, type LinkKind } from './codeLinks';

const TITLES: Record<LinkKind, string> = { ref: 'Open', source: 'Open source', macro: 'Open macro' };

/** How long a plain click waits for a second one before it opens the link. */
const DOUBLE_CLICK_MS = 250;

export function codeLinks(ix: LinkIndex, open: (uniqueId: string, kind: LinkKind) => void): Extension {
	let pending: ReturnType<typeof setTimeout> | undefined;
	const matcher = new MatchDecorator({
		regexp: JINJA,
		decorate(add, from, _to, match) {
			for (const l of scanLinks(match[0], ix))
				add(
					from + l.start,
					from + l.end,
					Decoration.mark({
						class: 'cm-code-link',
						attributes: { 'data-link': l.uniqueId, 'data-kind': l.kind, title: `${TITLES[l.kind]} ${l.name}` }
					})
				);
		}
	});

	const plugin = ViewPlugin.fromClass(
		class {
			decorations: DecorationSet;
			constructor(view: EditorView) {
				this.decorations = matcher.createDeco(view);
			}
			update(u: ViewUpdate) {
				this.decorations = matcher.updateDeco(u, this.decorations);
			}
		},
		{
			decorations: (v) => v.decorations,
			eventHandlers: {
				click(e, view) {
					clearTimeout(pending);
					const el = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-link]') : null;
					if (!el) return false;
					const go = () => open(el.dataset.link!, el.dataset.kind as LinkKind);
					// Cmd-click opens at once, whatever else is going on
					if (e.metaKey || e.ctrlKey) {
						e.preventDefault();
						go();
						return true;
					}
					// a plain single click opens after the double-click window, so a double or triple
					// click still selects the word or line; a drag that selected text never opens
					if (e.detail !== 1 || !view.state.selection.main.empty) return false;
					pending = setTimeout(() => {
						if (view.state.selection.main.empty) go();
					}, DOUBLE_CLICK_MS);
					return false;
				}
			}
		}
	);

	const theme = EditorView.theme({
		'.cm-code-link': {
			cursor: 'pointer',
			textDecoration: 'underline',
			textDecorationColor: 'color-mix(in srgb, currentColor 45%, transparent)',
			textUnderlineOffset: '2px'
		},
		'.cm-code-link:hover': { textDecorationColor: 'currentColor' }
	});

	return [plugin, theme];
}
