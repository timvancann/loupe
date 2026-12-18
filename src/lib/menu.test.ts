import { describe, expect, it, vi } from 'vitest';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('./actions', () => ({ runAction: vi.fn() }));
vi.mock('./stores/app.svelte', () => ({ app: { projectId: 1, rerunLast: vi.fn(), notify: vi.fn(), error: vi.fn() } }));

const { menuSpec } = await import('./menu');
const { BINDINGS, accelerator, matchKey } = await import('./keys');

const spec = menuSpec();
const bindingItems = spec.flatMap((s) => s.items.flatMap((i) => (i.kind === 'binding' ? [{ menu: s.text, ...i }] : [])));

describe('app menu', () => {
	it('lists every binding that names a menu, once, in that menu', () => {
		const wanted = BINDINGS.filter((b) => b.menu);
		expect(bindingItems.map((i) => i.binding.id).sort()).toEqual(wanted.map((b) => b.id).sort());
		for (const i of bindingItems) expect(i.menu).toBe(i.binding.menu);
	});
	it('covers ruling 8: run, rerun, cancel, Changes bases, search, shortcuts', () => {
		const ids = bindingItems.map((i) => i.binding.id);
		expect(ids).toEqual(expect.arrayContaining(['focus-command', 'cancel-run', 'search', 'shortcuts', 'rerun', 'changes-uncommitted', 'changes-branch', 'changes-production', 'changes-my-dev']));
		// every item of ours is a binding: nothing in the menu that the `?` sheet doesn't list
		const ours = spec.flatMap((s) => s.items).filter((i) => i.kind !== 'predefined' && i.kind !== 'separator');
		expect(ours.every((i) => i.kind === 'binding')).toBe(true);
		expect(bindingItems.find((i) => i.binding.id === 'changes-branch')?.binding.action).toEqual({ type: 'changesBase', kind: 'branch' });
	});
	it('shows the key as the accelerator, and the key does what the item does', () => {
		for (const { binding, accelerator: acc } of bindingItems) {
			expect(acc).toBe(accelerator(binding));
			const c = binding.chords[0];
			if (!c?.mod) {
				expect(acc).toBeNull(); // a plain key in the menu would steal typing
				continue;
			}
			const a = matchKey({ key: c.key, metaKey: true, shiftKey: !!c.shift }, { inInput: false, model: false, pending: null });
			expect(a).toEqual(binding.action);
		}
		expect(bindingItems.find((i) => i.binding.id === 'cancel-run')?.accelerator).toBe('CmdOrCtrl+.');
	});
	it('opens Settings from the app menu and while typing', () => {
		const item = bindingItems.find(i => i.binding.id === 'settings');
		expect(item).toMatchObject({ menu: 'loupe', accelerator: 'CmdOrCtrl+,' });
		expect(matchKey({ key: ',', metaKey: true }, { inInput: true, model: false, pending: null })).toEqual({ type: 'settings' });
	});
	it('keeps an Edit menu so copy and paste work in text fields', () => {
		const edit = spec.find((s) => s.text === 'Edit')!;
		expect(edit.items.filter((i) => i.kind === 'predefined').map((i) => (i.kind === 'predefined' ? i.item : ''))).toEqual(['Undo', 'Redo', 'Cut', 'Copy', 'Paste', 'SelectAll']);
	});
});
