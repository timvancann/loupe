// The native app menu (ruling 8). Every item of ours comes from BINDINGS in keys.ts (the ones
// with a `menu`), Rerun and the Changes bases included, so the menu, the keyboard and the `?`
// sheet never disagree. Items run through runAction, as the keys do. Plain-key bindings get no
// accelerator, since a menu key would steal typing.

import { selectFieldText } from './selectText';
import { inTauri } from './api';
import { runAction } from './actions';
import { accelerator, BINDINGS, type Binding } from './keys';

type Predefined = 'About' | 'Hide' | 'HideOthers' | 'ShowAll' | 'Quit' | 'Undo' | 'Redo' | 'Cut' | 'Copy' | 'Paste' | 'SelectAll' | 'Minimize' | 'Maximize' | 'Fullscreen' | 'CloseWindow';

export type MenuItemSpec =
	| { kind: 'binding'; binding: Binding; accelerator: string | null }
	| { kind: 'predefined'; item: Predefined }
	| { kind: 'separator' };

export interface SubmenuSpec {
	text: string;
	items: MenuItemSpec[];
}

const MENUS = ['loupe', 'File', 'View', 'Go', 'Run', 'Help'] as const;

/** The menu bar: the app menu, then File, Edit, View, Go, Run, Window, Help. */
export function menuSpec(bindings: readonly Binding[] = BINDINGS): SubmenuSpec[] {
	const of = (menu: (typeof MENUS)[number]): MenuItemSpec[] =>
		bindings.filter((b) => b.menu === menu && b.action && typeof b.action !== 'function').map((b) => ({ kind: 'binding', binding: b, accelerator: accelerator(b) }));
	const pre = (...items: Predefined[]): MenuItemSpec[] => items.map((item) => ({ kind: 'predefined', item }));
	const sep: MenuItemSpec = { kind: 'separator' };
	return [
		// the first submenu is always the app menu on macOS, whatever its text
		{ text: 'loupe', items: [...pre('About'), sep, ...of('loupe'), sep, ...pre('Hide', 'HideOthers', 'ShowAll'), sep, ...pre('Quit')] },
		{ text: 'File', items: [...of('File'), sep, ...pre('CloseWindow')] },
		// without an Edit menu, Cmd C and Cmd V stop working in text fields on macOS
		{ text: 'Edit', items: [...pre('Undo', 'Redo'), sep, ...pre('Cut', 'Copy', 'Paste', 'SelectAll')] },
		{ text: 'View', items: [...of('View'), sep, ...pre('Fullscreen')] },
		{ text: 'Go', items: of('Go') },
		{ text: 'Run', items: of('Run') },
		{ text: 'Window', items: pre('Minimize', 'Maximize') },
		{ text: 'Help', items: of('Help') }
	];
}

/** Builds the menu and sets it as the app menu. Outside Tauri there is none. */
export async function installMenu() {
	if (!inTauri) return;
	const { Menu, MenuItem, PredefinedMenuItem, Submenu } = await import('@tauri-apps/api/menu');
	const submenus = [];
	for (const sub of menuSpec()) {
		const items = [];
		for (const it of sub.items) {
			if (it.kind === 'separator') items.push(await PredefinedMenuItem.new({ item: 'Separator' }));
			else if (it.kind === 'predefined' && it.item === 'SelectAll') {
				items.push(await MenuItem.new({
					id: 'select-all', text: 'Select All', accelerator: 'CmdOrCtrl+A',
					action: () => { if (!selectFieldText()) document.execCommand('selectAll'); }
				}));
			}
			else if (it.kind === 'predefined') items.push(await PredefinedMenuItem.new({ item: it.item === 'About' ? { About: null } : it.item }));
			else {
				const b = it.binding;
				const action = b.action;
				items.push(
					await MenuItem.new({
						id: b.id,
						text: b.label,
						accelerator: it.accelerator ?? undefined,
						action: () => action && typeof action !== 'function' && runAction(action)
					})
				);
			}
		}
		submenus.push(await Submenu.new({ text: sub.text, items }));
	}
	const menu = await Menu.new({ items: submenus });
	await menu.setAsAppMenu();
}
