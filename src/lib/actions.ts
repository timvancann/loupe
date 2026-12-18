// Runs a key-binding action (keys.ts) from wherever it came from: the keyboard, the search
// palette, or the app menu. Page actions (tabs, model keys) go to the page's own handler.

import { agents } from './stores/agents.svelte';
import { goto } from '$app/navigation';
import { api, type ChangeBaseKind } from './api.ts';
import type { Action } from './keys.ts';
import { changesHref } from './paths.ts';
import { app } from './stores/app.svelte.ts';

/** The Changes page on that base. */
async function openChanges(kind: ChangeBaseKind) {
	const pid = app.projectId;
	if (pid == null) return app.notify('Open a project first');
	try {
		await api.setChangeBase(pid, kind);
		await goto(changesHref(pid));
	} catch (e) {
		app.error(e);
	}
}

export function runAction(a: Action) {
	switch (a.type) {
		case 'settings':
			app.paletteOpen = app.switcherOpen = app.shortcutsOpen = false;
			agents.settingsOpen = true;
			break;
		case 'search':
			app.openPalette();
			break;
		case 'commandMode':
			app.openPalette('>');
			break;
		case 'focusCommand':
			app.commandEl?.focus();
			break;
		case 'cancelRun':
			app.cancel();
			break;
		case 'back':
			history.back();
			break;
		case 'forward':
			history.forward();
			break;
		case 'switchProject':
			app.switcherOpen = true;
			break;
		case 'toggleSidebar':
			app.toggleSidebar();
			break;
		case 'toggleDrawer':
			if (app.projectId != null) app.drawerOpen = !app.drawerOpen;
			break;
		case 'shortcuts':
			app.shortcutsOpen = !app.shortcutsOpen;
			break;
		case 'rerun':
			app.rerunLast();
			break;
		case 'changesBase':
			openChanges(a.kind);
			break;
		default:
			app.page?.handle(a);
	}
}
