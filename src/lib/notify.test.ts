import { describe, expect, it } from 'vitest';
import type { RunSummary } from './api';
import { badgeAfter, runNotification } from './notify';

const run = (over: Partial<RunSummary>): RunSummary => ({
	id: 7,
	projectId: 1,
	command: 'build -s +fct_orders',
	target: null,
	deferred: false,
	status: 'success',
	startedAt: null,
	finishedAt: null,
	counts: { success: 12 },
	total: 12,
	source: 'local',
	gitSha: null,
	gitBranch: null,
	firstFailure: null,
	...over
});

describe('run notifications', () => {
	it('says what finished, and names the first failure', () => {
		expect(runNotification(run({}))).toEqual({ title: 'dbt build finished', body: '12 ok' });
		expect(runNotification(run({ status: 'error', counts: { success: 10, error: 1, skipped: 1 }, firstFailure: { uniqueId: 'model.x.fct_orders', name: 'fct_orders' } }))).toEqual({
			title: 'dbt build failed',
			body: 'fct_orders failed. 10 ok 1 err 1 skip'
		});
		expect(runNotification(run({ status: 'cancelled', counts: {} })).body).toBe('no nodes');
	});
	it('counts failed runs on the badge, not others', () => {
		expect(badgeAfter(0, run({ status: 'error' }))).toBe(1);
		expect(badgeAfter(1, run({ status: 'error' }))).toBe(2);
		expect(badgeAfter(1, run({ status: 'success' }))).toBe(1);
		expect(badgeAfter(0, run({ status: 'cancelled' }))).toBe(0);
	});
});
