// Popovers close when a full overlay (search palette, shortcuts sheet) opens over them, so a
// help card or menu never sits on top of the dimmed page.

const EVENT = 'loupe:dismiss-popovers';

/** Called by an overlay as it opens. */
export function dismissPopovers() {
	if (typeof window !== 'undefined') window.dispatchEvent(new Event(EVENT));
}

/** Runs `close` when an overlay opens; returns the cleanup, for `$effect(() => onDismiss(...))`. */
export function onDismiss(close: () => void): () => void {
	window.addEventListener(EVENT, close);
	return () => window.removeEventListener(EVENT, close);
}
