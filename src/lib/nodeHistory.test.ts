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
	expect(prod.bars.map((r) => r.value)).toEqual([8, 12]);
	expect(prod.bars[0].at).toBe(rows[4].runStartedAt);
	expect(prod.median).toBe(10);
	expect(assetHistory(rows, 'local').median).toBe(800);
	expect(assetHistory(rows, 'ci').bars.map((r) => r.runId)).toEqual([3]);
});

it('prefers recorded durations and leaves missing or skipped results in the table', () => {
	const rows = [row('local', 3, 20), row('prod', 2, null), { ...row('prod', 1, 0), status: 'skipped' }];
	expect(assetHistory(rows, null).source).toBe('local');
	expect(assetHistory(rows, 'prod').bars).toEqual([]);
	expect(assetHistory(rows, 'prod').rows).toHaveLength(2);
	expect(assetHistory([row('ci', 1, 0)], null).bars[0].value).toBe(0);
	expect(assetHistory([], null).bars).toEqual([]);
});
