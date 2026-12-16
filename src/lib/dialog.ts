// Native folder picker inside Tauri; in the browser mock a fixed fake path stands in.
import { inTauri } from './api';

export async function pickFolder(fakePath: string): Promise<string | null> {
	if (!inTauri) return fakePath;
	const { open } = await import('@tauri-apps/plugin-dialog');
	const picked = await open({ directory: true });
	return typeof picked === 'string' ? picked : null;
}
