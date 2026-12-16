import { describe, expect, it } from 'vitest';
import type { ArtifactLocation, RunSummary } from './api';
import { filterBySource, isImported, matchesRunSources, previousRun, sourceOptions, sourceWarning } from './sources';

const run = (id: number, source: string, startedAt: string, command = 'build'): RunSummary => ({
	id,
	projectId: 1,
	command,
	target: null,
	deferred: false,
	status: 'success',
	startedAt,
	finishedAt: null,
	counts: {},
	total: null,
	source,
	gitSha: null,
	gitBranch: null,
	firstFailure: null
});
const loc = (name: string): ArtifactLocation => ({ name, path: `/x/${name}`, exists: true, lastScanAt: null, lastSuccessAt: null, lastScan: null });

describe('run sources', () => {
	it('finds the source picker with common import terminology', () => {
		for (const q of ['locations', 'CI', 'import runs', 'cloud', 'run history']) expect(matchesRunSources(q)).toBe(true);
		expect(matchesRunSources('lineage')).toBe(false);
	});
	it('keeps an incomplete scan visible after a mount returns', () => {
		const prod = loc('prod');
		expect(sourceWarning(prod)).toBeNull();
		expect(sourceWarning({ ...prod, exists: false })).toBe('prod unavailable');
		for (const lastScan of [
			{ imported: 0, skippedFiles: 0, firstError: 'offline' },
			{ imported: 2, skippedFiles: 1, firstError: null }
		]) expect(sourceWarning({ ...prod, lastScan })).toBe('prod sync incomplete');
	});
	const runs = [run(3, 'prod', '2026-12-03'), run(2, 'local', '2026-12-02'), run(1, 'ci', '2026-12-01')];
	it('offers all, local and each location, or nothing without locations', () => {
		expect(sourceOptions([loc('prod'), loc('ci')])).toEqual(['all', 'local', 'prod', 'ci']);
		expect(sourceOptions([])).toEqual([]);
		expect(sourceOptions([], runs)).toEqual(['all', 'local', 'prod', 'ci']);
	});
	it('filters by source', () => {
		expect(filterBySource(runs, 'all')).toHaveLength(3);
		expect(filterBySource(runs, 'local').map((r) => r.id)).toEqual([2]);
		expect(filterBySource(runs, 'prod').map((r) => r.id)).toEqual([3]);
		expect(isImported(runs[0])).toBe(true);
		expect(isImported(runs[1])).toBe(false);
	});
	it('compares a timeline only within its source', () => {
		const list = [run(5, 'prod', '2026-12-05'), run(4, 'local', '2026-12-04'), run(3, 'prod', '2026-12-03'), run(2, 'local', '2026-12-02')];
		expect(previousRun(list, list[0])?.id).toBe(3);
		expect(previousRun(list, list[1])?.id).toBe(2);
		expect(previousRun(list, list[3])).toBeNull();
	});
});
