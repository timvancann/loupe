import { describe, expect, it } from 'vitest';
import { mockDefaultChangeSet } from './mock';
import { defaultBuild, estimateText, recommendation } from './buildPlan';

describe('Build plan', () => {
	it('suggests a wider check for column risk while still offering a smaller build', () => {
		const set = mockDefaultChangeSet();
		expect(recommendation(set)).toMatchObject({ which: 'impacted', pending: 2 });
		expect(set.plan.command).toBe('build -s stg_payments int_refunds');
		expect(recommendation({ ...set, impact: [] }).which).toBe('outstanding');
	});
	it('does not ask for pointless rebuilds of untested models', () => {
		const set = structuredClone(mockDefaultChangeSet());
		set.impact = [];
		for (const c of set.plan.checks) c.state = 'untested';
		expect(recommendation(set)).toMatchObject({ which: null, pending: 0 });
	});
	it('defaults to the remaining work, including when there is none', () => {
		const set = structuredClone(mockDefaultChangeSet());
		expect(defaultBuild(set)).toBe('outstanding');
		for (const c of set.plan.checks) c.state = 'verified';
		expect(defaultBuild(set)).toBe('outstanding');
		expect(recommendation(set).pending).toBe(0);
		for (const c of set.plan.checks) c.state = 'unavailable';
		expect(defaultBuild(set)).toBe('changed');
	});
	it('makes missing timing history explicit', () => {
		const estimate = { parallel: 3, serial: 5, timed: 2, total: 3 };
		expect(estimateText(estimate)).toContain('2/3 tasks');
		expect(estimateText({ ...estimate, timed: 0 })).toBe('No timing history');
	});
});
