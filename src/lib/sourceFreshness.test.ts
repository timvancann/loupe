import { describe, expect, it } from 'vitest';
import type { FreshnessHistory, FreshnessSeries } from './api';
import { sourceFreshnessView } from './sourceFreshness';
import { nodeGlyph } from './status';
import { formatSpan } from './format';

describe('formatSpan', () => {
	it('uses the same units as ages', () => {
		expect([formatSpan(24 * 3600), formatSpan(48 * 3600), formatSpan(36 * 3600), formatSpan(1800)]).toEqual(['24h', '2d', '36h', '30 min']);
	});
});

const series = (source: string, uniqueId: string, ages: number[], warnAfter: number): FreshnessSeries => ({
	source,
	uniqueId,
	name: uniqueId,
	warnAfter,
	errorAfter: warnAfter * 2,
	points: ages.map((ageSecs, i) => ({ checkedAt: `2026-12-1${i}T00:00:00Z`, status: ageSecs > warnAfter ? 'warn' : 'pass', maxLoadedAt: null, ageSecs }))
});
const hist: FreshnessHistory = {
	sources: ['local', 'prod'],
	defaultSource: 'prod',
	tables: [series('local', 'src.a', [10, 30], 24), series('prod', 'src.a', [5, 14], 12), series('local', 'src.b', [1], 24)]
};

describe('nodeGlyph', () => {
	it('a stale source is always the clock', () => {
		expect(nodeGlyph('warn', 'source')).toBe('stale');
		expect(nodeGlyph('error', 'source')).toBe('stale');
		expect(nodeGlyph('runtime error', 'source')).toBe('runtime error');
		expect(nodeGlyph('warn', 'model')).toBe('warn');
	});
});

describe('sourceFreshnessView', () => {
	it('shows prod when it has the source, with that check’s own limits', () => {
		const v = sourceFreshnessView(hist, 'src.a', null);
		expect(v.envs).toEqual(['local', 'prod']);
		expect(v.env).toBe('prod');
		expect(v.series?.warnAfter).toBe(12);
		expect(v.point).toMatchObject({ ageSecs: 14, status: 'warn' });
	});
	it('prefers the environment the header shows, so the two agree', () => {
		expect(sourceFreshnessView(hist, 'src.a', null, 'local')).toMatchObject({ env: 'local', point: { ageSecs: 30 } });
		expect(sourceFreshnessView(hist, 'src.a', 'prod', 'local').env).toBe('prod');
	});
	it('the user can pick local; a source prod does not have falls back to local', () => {
		expect(sourceFreshnessView(hist, 'src.a', 'local').point).toMatchObject({ ageSecs: 30, status: 'warn' });
		const b = sourceFreshnessView(hist, 'src.b', 'prod');
		expect([b.env, b.envs]).toEqual(['local', ['local']]);
	});
	it('nothing checked yet', () => {
		expect(sourceFreshnessView(hist, 'src.c', null)).toEqual({ envs: [], env: null, series: null, point: null });
		expect(sourceFreshnessView(null, 'src.a', null).point).toBeNull();
	});
});
