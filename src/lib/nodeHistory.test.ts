import { expect, it } from 'vitest';
import type { NodeHistoryEntry } from './api';
import { assetDuration, assetHistory } from './nodeHistory';

function row(source: string, runId: number, executionTime: number | null): NodeHistoryEntry {
	return { source, runId, executionTime, status: 'success', command: 'build', completedAt: null, runStartedAt: '2026-01-01T00:00:00Z' };
}

it('distinguishes short runs, zero and absent measurements', () => {
	expect(assetDuration(0.015128)).toBe('15 ms');
	expect(assetDuration(0.0004)).toBe('<1 ms');
	expect(assetDuration(0)).toBe('0 ms');
	expect(assetDuration(null)).toBe('—');
	expect(assetDuration(90)).toBe('1:30');
});

it('keeps production timings separate, even when local runs are newer', () => {
	const rows = [row('local', 5, 800), row('prod', 4, 12), row('ci', 3, 5), row('prod', 2, null), row('prod', 1, 8)];
	const prod = assetHistory(rows, null);
	expect(prod.sources).toEqual(['prod', 'ci', 'local']);
	expect(prod.source).toBe('prod');
	expect(prod.rows.map((r) => r.runId)).toEqual([4, 2, 1]);
	expect(prod.points.map((r) => r.value)).toEqual([8, 12]);
	expect(prod.points[0].at).toBe(rows[4].runStartedAt);
	expect(prod.median).toBe(10);
	expect(assetHistory(rows, 'local').median).toBe(800);
	expect(assetHistory(rows, 'ci').points.map((r) => r.runId)).toEqual([3]);
});

it('does not substitute production evidence for a selected source without runs', () => {
	const trend = assetHistory([row('prod', 1, 23)], 'local');
	expect(trend.sources).toEqual(['prod', 'local']);
	expect(trend.source).toBe('local');
	expect(trend.rows).toEqual([]);
});

it('prefers recorded durations and leaves missing or skipped results in the table', () => {
	const rows = [row('local', 3, 20), row('prod', 2, null), { ...row('prod', 1, 0), status: 'skipped' }];
	expect(assetHistory(rows, null).source).toBe('local');
	expect(assetHistory(rows, 'prod').points).toEqual([]);
	expect(assetHistory(rows, 'prod').rows).toHaveLength(2);
	expect(assetHistory([row('ci', 1, 0)], null).points[0].value).toBe(0);
	expect(assetHistory([], null).points).toEqual([]);
});

const now = Date.parse('2026-03-15T12:00:00Z');
const day = 86400000;
function timed(id: number, daysAgo: number, seconds: number, status = 'success') {
	return { ...row('prod', id, seconds), status, completedAt: new Date(now - daysAgo * day).toISOString() };
}

it('compares adjacent windows using successful runs, with no cross-source leakage', () => {
	const rows = [timed(5, 0, 900, 'error'), timed(4, 1, 15), timed(3, 7, 25), timed(2, 8, 10), timed(1, 15, 20)];
	const view = assetHistory(rows, null, 7, now);
	expect(view.points.map((p) => p.value)).toEqual([25, 15, 900]);
	expect(view.median).toBe(20);
	expect(view.p95).toBeCloseTo(24.5);
	expect(view.previous).toBe(10);
	expect(view.change).toBe(100);
	expect(view.rolling.map((p) => p.value)).toEqual([25, 20]);
	expect(assetHistory(rows, null, 0, now).previous).toBeNull();
	expect(assetHistory([timed(1, 10, 0), timed(2, 1, 4)], null, 7, now).change).toBeNull();
});

it('summarises two months by calendar day and drills back to individual runs', () => {
	const rows = Array.from({ length: 240 }, (_, i) => timed(240 - i, i / 4, i + 1, i === 100 ? 'error' : 'success'));
	const view = assetHistory(rows, null, 90, now);
	expect(view.points).toHaveLength(240);
	expect(view.days.length).toBeGreaterThanOrEqual(60);
	expect(view.days.filter((d) => d.errors)).toHaveLength(1);
	expect(assetHistory(rows, null, 7, now).rolling.at(-1)?.value).toBe(4);
	const bucket = view.days[10];
	expect(bucket.low).toBeLessThan(bucket.value);
	expect(bucket.high).toBeGreaterThan(bucket.value);
	const zoom = assetHistory(rows, null, 90, now, bucket.time);
	expect(zoom.days).toEqual([]);
	expect(zoom.rows).toHaveLength(bucket.count);
	expect(zoom.points.every((p) => new Date(p.time).toDateString() === new Date(bucket.time).toDateString())).toBe(true);
});

it('keeps undated entries in All without fabricating chart dates', () => {
	const missing = { ...row('prod', 1, 5), runStartedAt: null };
	expect(assetHistory([missing], null).rows).toHaveLength(1);
	expect(assetHistory([missing], null).points).toHaveLength(0);
	expect(assetHistory([missing], null, 30, now).rows).toHaveLength(0);
});
