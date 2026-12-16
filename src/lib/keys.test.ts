import { expect, it } from 'vitest';
import { listShortcut } from './keys';

it('leaves keyboard activation of focused controls to the browser', () => {
	const event = (tagName: string, extra = {}) => ({ target: { tagName }, ...extra }) as unknown as KeyboardEvent;
	for (const tag of ['BUTTON', 'A', 'SELECT', 'INPUT', 'TEXTAREA', 'DIV'])
		expect(listShortcut(event(tag))).toBe(false);
	expect(listShortcut(event('BODY'))).toBe(true);
	expect(listShortcut(event('BODY', { shiftKey: true }))).toBe(true);
	for (const key of ['defaultPrevented', 'ctrlKey', 'metaKey', 'altKey', 'isComposing'])
		expect(listShortcut(event('BODY', { [key]: true }))).toBe(false);
});
