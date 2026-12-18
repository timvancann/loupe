import { describe, expect, it } from 'vitest';
import { MIN_COLUMN, resultWidths, inRange, isNumericColumn, nextSort, pick, rangeOf, rowCount, sortedOrder, toCsv, toTsv } from './table';

describe('rowCount', () => {
	it('says when the rows filled the limit', () => {
		expect(rowCount({ rows: [1, 2], truncated: false })).toBe('2 rows');
		expect(rowCount({ rows: [1], truncated: false })).toBe('1 row');
		expect(rowCount({ rows: Array(100), truncated: true })).toBe('first 100 rows (limit)');
	});
});

describe('isNumericColumn', () => {
	it('counts a column of numbers and nulls as numeric, not an all-null one', () => {
		const rows = [
			[1, null, 'a', null],
			[null, 2.5, 'b', null]
		];
		expect([0, 1, 2, 3].map((i) => isNumericColumn(rows, i))).toEqual([true, true, false, false]);
	});
});

const rows: unknown[][] = [
	[3, 'b', null],
	[1, 'a10', 2.5],
	[2, 'a9', null],
	[10, 'c', 1]
];

describe('sorting', () => {
	it('cycles ascending, descending, off per column', () => {
		expect(nextSort(null, 1)).toEqual({ col: 1, dir: 'asc' });
		expect(nextSort({ col: 1, dir: 'asc' }, 1)).toEqual({ col: 1, dir: 'desc' });
		expect(nextSort({ col: 1, dir: 'desc' }, 1)).toBeNull();
		expect(nextSort({ col: 1, dir: 'desc' }, 0)).toEqual({ col: 0, dir: 'asc' });
	});
	it('sorts numbers as numbers and text naturally, nulls last both ways', () => {
		expect(sortedOrder(rows, null)).toEqual([0, 1, 2, 3]);
		expect(sortedOrder(rows, { col: 0, dir: 'asc' })).toEqual([1, 2, 0, 3]);
		expect(sortedOrder(rows, { col: 0, dir: 'desc' })).toEqual([3, 0, 2, 1]);
		expect(sortedOrder(rows, { col: 1, dir: 'asc' })).toEqual([2, 1, 0, 3]);
		expect(sortedOrder(rows, { col: 2, dir: 'asc' })).toEqual([3, 1, 0, 2]);
		expect(sortedOrder(rows, { col: 2, dir: 'desc' })).toEqual([1, 3, 0, 2]);
	});
});

describe('selection', () => {
	it('is the rectangle between anchor and focus, in display order', () => {
		const r = rangeOf({ row: 2, col: 1 }, { row: 1, col: 0 });
		expect(r).toEqual({ top: 1, bottom: 2, left: 0, right: 1 });
		expect(inRange(r, 1, 1)).toBe(true);
		expect(inRange(r, 3, 1)).toBe(false);
		const order = sortedOrder(rows, { col: 0, dir: 'asc' });
		expect(pick(rows, order, r)).toEqual([
			[2, 'a9'],
			[3, 'b']
		]);
	});
});

describe('copying', () => {
	it('TSV: tab-separated, null as text, tabs and newlines flattened', () => {
		expect(toTsv([[1, null, 'a\tb\nc']])).toBe('1\tnull\ta b c');
		expect(toTsv([[1, { x: 1 }]], ['id', 'obj'])).toBe('id\tobj\n1\t{"x":1}');
	});
	it('CSV: header, quoted fields with commas, quotes or newlines, null empty', () => {
		const csv = toCsv(['id', 'comment', 'amount'], [
			[1, 'gift, "rush"', null],
			[2, 'line\nbreak', 3.5]
		]);
		expect(csv).toBe('id,comment,amount\r\n1,"gift, ""rush""",\r\n2,"line\nbreak",3.5');
	});
});

describe('result column sizing', () => {
	it('includes offscreen values and keeps widths independent of row order', () => {
		const rows = Array.from({ length: 200 }, (_, i) => [i === 199 ? 'a much longer value' : 'x', i]);
		const widths = resultWidths(['a', 'b'], rows);
		expect(widths[0]).toBeGreaterThan(resultWidths(['a'], rows.slice(0, 25))[0]);
		expect(resultWidths(['a', 'b'], rows.reverse())).toEqual(widths);
		expect(widths[1]).toBe(MIN_COLUMN);
	});
	it('allows for headers, JSON, wide text and a bounded initial size', () => {
		expect(resultWidths(['a long header'], [])[0]).toBeGreaterThan(MIN_COLUMN);
		expect(resultWidths(['x'], [[{ hello: 'world' }]])).toEqual(resultWidths(['x'], [['{"hello":"world"}']]));
		expect(resultWidths(['x'], [['漢字漢字漢字']])[0]).toBeGreaterThan(resultWidths(['x'], [['abcdef']])[0]);
		expect(resultWidths(['x'], [['x'.repeat(10000)]])).toEqual([360]);
	});
});
