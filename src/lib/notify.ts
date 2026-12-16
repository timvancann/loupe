// Run-finished notifications through tauri-plugin-notification (ruling 7). A notification shows
// when a run finishes while the window is unfocused; clicking it focuses the window and opens the
// run. A failed run sets the dock badge, cleared when the window gets focus. Outside Tauri (the
// mock dev server) nothing is shown.

import { inTauri, type ProjectId, type RunId, type RunSummary } from './api';
import { commandVerb, formatCounts } from './status';

/** Title and body of a run's notification. A failure names its first failing node. */
export function runNotification(s: RunSummary): { title: string; body: string } {
	const verb = commandVerb(s.command);
	const counts = formatCounts(s.counts) || 'no nodes';
	switch (s.status) {
		case 'error':
			return {
				title: `dbt ${verb} failed`,
				body: s.firstFailure ? `${s.firstFailure.name} failed. ${counts}` : counts
			};
		case 'cancelled':
			return { title: `dbt ${verb} cancelled`, body: counts };
		default:
			return { title: `dbt ${verb} finished`, body: counts };
	}
}

/** The badge counts failed runs that finished while the window was away. */
export function badgeAfter(current: number, s: RunSummary): number {
	return s.status === 'error' ? current + 1 : current;
}

let badge = 0;
let permission: Promise<boolean> | null = null;

async function allowed(): Promise<boolean> {
	// asked on the first notification (ruling 7) and remembered; a failed check is not
	// remembered, so the next run asks again
	permission ??= (async () => {
		const n = await import('@tauri-apps/plugin-notification');
		if (await n.isPermissionGranted()) return true;
		return (await n.requestPermission()) === 'granted';
	})().catch((e) => {
		console.error('notification permission', e);
		permission = null;
		return false;
	});
	return permission;
}

/** Listens for notification clicks and window focus. `open` shows the run. */
export async function setupNotifications(open: (projectId: ProjectId, runId: RunId) => void) {
	if (!inTauri) return;
	const [{ onAction }, { getCurrentWindow }] = await Promise.all([import('@tauri-apps/plugin-notification'), import('@tauri-apps/api/window')]);
	const win = getCurrentWindow();
	await onAction((e) => {
		const extra = e.notification?.extra ?? {};
		const projectId = Number(extra.projectId);
		const runId = Number(extra.runId);
		focusWindow();
		if (projectId && runId) open(projectId, runId);
	});
	await win.onFocusChanged(({ payload: focused }) => {
		if (focused && badge > 0) {
			badge = 0;
			win.setBadgeCount(undefined).catch(() => {});
		}
	});
}

async function focusWindow() {
	const { getCurrentWindow } = await import('@tauri-apps/api/window');
	const win = getCurrentWindow();
	await win.unminimize().catch(() => {});
	await win.show().catch(() => {});
	await win.setFocus().catch(() => {});
}

/** Call when a run finished while the window was unfocused. */
export async function notifyRunFinished(s: RunSummary) {
	if (!inTauri) return;
	const next = badgeAfter(badge, s);
	if (next !== badge) {
		badge = next;
		const { getCurrentWindow } = await import('@tauri-apps/api/window');
		getCurrentWindow()
			.setBadgeCount(badge)
			.catch(() => {});
	}
	if (!(await allowed())) return;
	const { sendNotification } = await import('@tauri-apps/plugin-notification');
	sendNotification({ ...runNotification(s), extra: { projectId: s.projectId, runId: s.id } });
}
