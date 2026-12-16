// Run sources (locations spec §4): 'local' for runs loupe started, else an artifact location's
// name. The Runs page filters on it; the timeline compares only within one source.

import type { ArtifactLocation, RunSummary } from './api';

/** 'all', 'local' or a location name. */
export type SourceFilter = string;

/** Include saved history even after a location is removed. */
export function sourceOptions(locations: ArtifactLocation[], runs: { source: string }[] = []): SourceFilter[] {
	const names = new Set([...locations.map((l) => l.name), ...runs.map((r) => r.source)]);
	names.delete('local');
	return names.size ? ['all', 'local', ...names] : [];
}

export function filterBySource<T extends { source: string }>(runs: T[], source: SourceFilter): T[] {
	return source === 'all' ? runs : runs.filter((r) => r.source === source);
}

export const isImported = (r: { source: string }) => r.source !== 'local';

/** The run to compare a timeline with: the newest earlier run of the same command and source. */
export function previousRun(runs: RunSummary[], run: RunSummary): RunSummary | null {
	return (
		runs.find((x) => x.id !== run.id && x.command === run.command && x.source === run.source && (x.startedAt ?? '') < (run.startedAt ?? '')) ?? null
	);
}

/** A failed attempt stays visible even if the mount returns before the next sync. */
export function sourceWarning(l: ArtifactLocation): string | null {
	if (!l.exists) return l.name + ' unavailable';
	if (l.lastScan?.firstError || l.lastScan?.skippedFiles) return l.name + ' sync incomplete';
	return null;
}

export function matchesRunSources(query: string): boolean {
	return ['run sources', 'locations', 'import runs', 'import run history', 'cloud storage', 'mounted folder', 'ci', 'production runs']
		.some((alias) => alias.includes(query.trim().toLowerCase()));
}
