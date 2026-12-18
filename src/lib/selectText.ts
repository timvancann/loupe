import { EditorView } from '@codemirror/view';
import { selectAll } from '@codemirror/commands';

/** Shared by the native Edit menu (which can consume Cmd+A before WKWebView)
 * and browser keydown. CodeMirror only renders the visible part of a document. */
export function selectFieldText(): boolean {
	const field = document.activeElement;
	if (field instanceof HTMLTextAreaElement || (field instanceof HTMLInputElement && /^(text|search|url|tel|password|email)$/.test(field.type))) {
		field.select();
		return true;
	}
	const selection = window.getSelection();
	const anchor = selection?.anchorNode;
	const origin = field && field !== document.body ? field : anchor instanceof Element ? anchor : anchor?.parentElement;
	const editor = origin?.closest('.cm-editor');
	if (editor) {
		const view = EditorView.findFromDOM(editor as HTMLElement);
		if (!view) return false;
		view.focus();
		return selectAll(view);
	}
	const block = origin?.closest('pre, [contenteditable="true"]');
	if (!block || !selection) return false;
	selection.selectAllChildren(block);
	return true;
}
