import { describe, expect, it } from 'vitest';
import type { LogLine, NodeResult } from './api';
import { changeText, compareRuns, filterLog, flagText, levelCounts, logTime, splitHits } from './runLog';

const line = (level: LogLine['level'], message: string, uniqueId: string | null = null, code: string | null = null): LogLine => ({
	ts: '2026-12-13T11:07:41.102988Z',
	level,
	code,
	event: null,
	uniqueId,
	message
});

const lines = [
	line('info', 'Running with dbt-fusion'),
	line('warn', 'Unused configuration paths', null, '1097'),
	line('info', 'Started model main.broken', 'model.p.broken', 'Q011'),
	line('error', 'Database Error in model broken', 'model.p.broken', '1308'),
	line('warn', 'Warned test accepted_values', 'test.p.av', 'Q007')
];
const msgs = (ls: LogLine[]) => ls.map((l) => l.message);

describe('log filter', () => {
	it('keeps one level, as its count says', () => {
		expect(msgs(filterLog(lines, { level: 'warn', node: null, query: '' }))).toEqual(['Unused configuration paths', 'Warned test accepted_values']);
		expect(msgs(filterLog(lines, { level: 'error', node: null, query: '' }))).toEqual(['Database Error in model broken']);
		expect(filterLog(lines, { level: 'all', node: null, query: '' })).toHaveLength(5);
	});
	it('scopes to a node and searches message and code', () => {
		expect(msgs(filterLog(lines, { level: 'all', node: 'model.p.broken', query: '' }))).toEqual(['Started model main.broken', 'Database Error in model broken']);
		expect(msgs(filterLog(lines, { level: 'all', node: null, query: '1097' }))).toEqual(['Unused configuration paths']);
		expect(msgs(filterLog(lines, { level: 'all', node: null, query: 'DATABASE' }))).toEqual(['Database Error in model broken']);
		expect(filterLog(lines, { level: 'error', node: 'test.p.av', query: '' })).toEqual([]);
	});
	it('counts levels and reads the time', () => {
		expect(levelCounts(lines)).toEqual({ info: 2, warn: 2, error: 1 });
		// local time, as the run header shows it
		const ts = '2026-12-13T11:07:41.102988Z';
		expect(logTime(ts)).toBe(new Date(ts).toTimeString().slice(0, 8));
		expect(logTime(ts)).toMatch(/^\d\d:07:41$/);
		expect(logTime(null)).toBe('');
		expect(logTime('nope')).toBe('');
	});
	it('cuts search hits out for highlighting, any case', () => {
		expect(splitHits('Database Error in DATA', 'data')).toEqual([
			{ text: 'Data', hit: true },
			{ text: 'base Error in ', hit: false },
			{ text: 'DATA', hit: true }
		]);
		expect(splitHits('abc', '')).toEqual([{ text: 'abc', hit: false }]);
		expect(splitHits('abc', 'x')).toEqual([{ text: 'abc', hit: false }]);
	});
});

const res = (id: string, status: string, secs: number | null): NodeResult => ({
	uniqueId: `model.p.${id}`,
	name: id,
	resourceType: 'model',
	status,
	thread: null,
	startedAt: null,
	completedAt: null,
	executionTime: secs,
	message: null,
	failures: null
});

describe('compare runs', () => {
	it('flags fails here, passes there first and lines up both sides', () => {
		const here = [res('a', 'success', 10), res('b', 'error', 2), res('c', 'success', 5), res('only_here', 'success', 1)];
		const there = [res('a', 'success', 5), res('b', 'success', 3), res('c', 'error', 4), res('only_there', 'success', 1)];
		const rows = compareRuns(here, there);
		expect(rows.map((r) => [r.name, r.flag])).toEqual([
			['b', 'failsHere'],
			['c', 'failsThere'],
			['a', null],
			['only_here', null],
			['only_there', null]
		]);
		expect(rows[2].change).toBe(1);
		expect(rows[3].there).toBeNull();
		expect(rows[4].here).toBeNull();
		expect(rows[4].change).toBeNull();
	});
	it('flags every other status difference too, success and pass alike', () => {
		const rows = compareRuns(
			[res('w', 'warn', 2), res('s', 'skipped', 0), res('same', 'pass', 1), res('e', 'error', 1)],
			[res('w', 'success', 2), res('s', 'success', 3), res('same', 'success', 1), res('e', 'skipped', 0)]
		);
		const by = new Map(rows.map((r) => [r.name, r]));
		expect(by.get('w')!.flag).toBe('changed');
		expect(flagText(by.get('w')!)).toBe('warn here, success there');
		expect(by.get('s')!.flag).toBe('changed');
		expect(by.get('e')!.flag).toBe('changed');
		expect(by.get('same')!.flag).toBeNull();
		// no change on skipped or failed rows
		expect(by.get('s')!.change).toBeNull();
		expect(by.get('e')!.change).toBeNull();
		expect(rows.filter((r) => r.flag)).toHaveLength(3);
	});
	it('words the duration change', () => {
		expect(changeText(0.27)).toBe('27% slower');
		expect(changeText(-0.4)).toBe('40% faster');
		expect(changeText(0.05)).toBe('');
		expect(changeText(null)).toBe('');
	});
});
