import { expect, it } from 'vitest';
import css from '../app.css?raw';

// WCAG relative luminance for the opaque sRGB palette in app.css.
function luminance(hex: string) {
	const [r, g, b] = [1, 3, 5].map((i) => {
		const c = parseInt(hex.slice(i, i + 2), 16) / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	});
	return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string) {
	const x = luminance(a);
	const y = luminance(b);
	return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

const [light, dark] = css.split('@media (prefers-color-scheme: dark)');
for (const [mode, rules] of Object.entries({ light, dark })) {
	it('keeps small text legible in ' + mode + ' mode, including on selected rows', () => {
		const palette = Object.fromEntries([...rules.matchAll(/--([\w-]+):\s*(#[\da-f]{6});/gi)].map(([, name, hex]) => [name, hex]));
		for (const bg of ['bg', 'surface', 'raised', 'selected']) {
			for (const fg of ['text', 'muted', 'accent', 'ok', 'warn', 'err']) {
				expect(contrast(palette[fg], palette[bg]), fg + ' on ' + bg).toBeGreaterThanOrEqual(4.5);
			}
		}
		expect(contrast('#ffffff', palette['accent-fill'])).toBeGreaterThanOrEqual(4.5);
	});
}
