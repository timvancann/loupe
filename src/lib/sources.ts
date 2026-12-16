// Run sources (locations spec §4): 'local' for runs loupe started, else an artifact location's
// name. The Runs page filters on it; the timeline compares only within one source.

import type { ArtifactLocation, RunSummary } from './api';

/** 'all', 'local' or a location name. */
export type SourceFilter = string;

/** All, local, then each location; empty when there are no locations (no filter shown). */
export function sourceOptions(locations: ArtifactLocation[]): SourceFilter[] {
	return locations.length ? ['all', 'local', ...locations.map((l) => l.name)] : [];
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
