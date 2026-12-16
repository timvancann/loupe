import { describe, expect, it } from 'vitest';
import type { NodeResult } from './api';
import { buildTimeline, fitLabel, LABEL_CHAR_PX } from './timeline';

const T0 = 1e12;
const res = (id: string, start: number, end: number | null, status = 'success'): NodeResult => ({
	uniqueId: id,
	name: id,
	resourceType: 'model',
	status,
	thread: null,
	startedAt: new Date(T0 + start * 1000).toISOString(),
	completedAt: end == null ? null : new Date(T0 + end * 1000).toISOString(),
	executionTime: end == null ? null : end - start,
	message: null,
	failures: null
});

describe('live timeline', () => {
	it('grows running bars to now and stretches the span to now', () => {
		const results = [res('a', 0, 4), res('b', 2, null, 'running')];
		const m = buildTimeline(results, [], { now: T0 + 10_000 });
		const b = m.rows.flatMap((r) => r.bars).find((x) => x.uniqueId === 'b')!;
		expect(b.running).toBe(true);
		expect(b.end).toBe(10);
		expect(m.span).toBe(10);
		expect(m.t0).toBe(T0);
	});
	it('leaves running bars out of a finished view', () => {
		const m = buildTimeline([res('a', 0, 4), res('b', 2, null, 'running')], []);
		expect(m.rows.flatMap((r) => r.bars).map((x) => x.uniqueId)).toEqual(['a']);
		expect(m.span).toBe(4);
	});
	it('gives every node its own row by start time in one-row-per-node mode', () => {
		const m = buildTimeline([res('c', 5, 6), res('a', 0, 1), res('b', 0.5, 2)], [], { perNode: true });
		expect(m.rows.map((r) => [r.lane, r.bars[0].uniqueId])).toEqual([
			[1, 'a'],
			[2, 'b'],
			[3, 'c']
		]);
	});
});

describe('skipped nodes', () => {
	it('are a point in time, not a bar', () => {
		const m = buildTimeline([res('a', 0, 30), res('s', 2, 27, 'skipped')], []);
		const s = m.rows.flatMap((r) => r.bars).find((b) => b.uniqueId === 's')!;
		expect(s.end).toBe(s.start);
	});
});

describe('bar labels', () => {
	const px = (chars: number) => chars * LABEL_CHAR_PX + 8;
	it('shows the whole name when it fits', () => {
		expect(fitLabel('fct_orders', px(10))).toBe('fct_orders');
		expect(fitLabel('fct_orders', px(40))).toBe('fct_orders');
	});
	it('cuts a long name with an ellipsis', () => {
		expect(fitLabel('fct_orders', px(6))).toBe('fct_o…');
		expect(fitLabel('fct_orders', px(4))).toBe('fct…');
	});
	it('shows nothing when fewer than three characters fit', () => {
		expect(fitLabel('fct_orders', px(3))).toBeNull();
		expect(fitLabel('fct_orders', 4)).toBeNull();
	});
});
