// Status and resource-type helpers shared by every view. Status is never shown by colour alone:
// every kind has a glyph (see StatusGlyph.svelte). 'none' draws nothing: "not configured" and
// unknown states are plain muted text.

export type StatusKind = 'success' | 'error' | 'warn' | 'running' | 'stale' | 'skipped' | 'never' | 'none';

export function statusKind(status: string | null | undefined): StatusKind {
	switch ((status ?? '').toLowerCase()) {
		case 'success':
		case 'pass':
			return 'success';
		case 'error':
		case 'fail':
		case 'runtime error':
			return 'error';
		case 'warn':
			return 'warn';
		case 'running':
		case 'started':
		case 'executing':
		case 'queued':
			return 'running';
		case 'stale':
			return 'stale';
		case 'skipped':
		case 'cancelled':
			return 'skipped';
		case 'never':
		case 'not run':
			return 'never';
		default:
			return 'none';
	}
}

/** The glyph for a node's own status: a source's warn or error is a freshness result, so it is
 * stale (the clock), never the warn triangle or the error cross. */
export function nodeGlyph(status: string | null | undefined, resourceType: string): string | null | undefined {
	return resourceType === 'source' && (status === 'warn' || status === 'error') ? 'stale' : status;
}

/** Statuses that belong in a "needs attention" style list. */
export function isProblem(status: string | null | undefined): boolean {
	const k = statusKind(status);
	return k === 'error' || k === 'warn';
}

export function isRunActive(status: string | null | undefined): boolean {
	return status === 'running' || status === 'queued';
}

const COUNT_LABELS: Record<string, string> = {
	success: 'ok',
	pass: 'pass',
	error: 'err',
	fail: 'fail',
	warn: 'warn',
	skipped: 'skip'
};
const COUNT_ORDER = ['success', 'pass', 'error', 'fail', 'warn', 'skipped'];

/** "198 ok 2 err 12 skip": known keys in a fixed order, then any others; zeros dropped. */
export function formatCounts(counts: Record<string, number>): string {
	const keys = [
		...COUNT_ORDER.filter((k) => k in counts),
		...Object.keys(counts).filter((k) => !COUNT_ORDER.includes(k)).sort()
	];
	return keys
		.filter((k) => counts[k] > 0)
		.map((k) => `${counts[k]} ${COUNT_LABELS[k] ?? k}`)
		.join(' ');
}

/** Number of nodes that reached a final status. */
export function doneCount(counts: Record<string, number>): number {
	return Object.entries(counts)
		.filter(([k]) => k !== 'running' && k !== 'queued')
		.reduce((sum, [, v]) => sum + v, 0);
}

const TYPE_PLURAL: Record<string, string> = {
	model: 'Models',
	source: 'Sources',
	seed: 'Seeds',
	snapshot: 'Snapshots',
	exposure: 'Exposures',
	analysis: 'Analyses',
	test: 'Tests',
	unit_test: 'Unit tests',
	semantic_model: 'Semantic models',
	metric: 'Metrics'
};
export const TYPE_ORDER = ['model', 'source', 'seed', 'snapshot', 'exposure', 'analysis'];

/**
 * Colour token per resource type, used only in the lineage graph and its legend and type filter;
 * everywhere else type glyphs are muted so colour stays for status.
 * cat-7 and cat-8 were picked to stay apart from the others under deuteranopia and protanopia.
 */
export const TYPE_TONES: Record<string, string> = {
	model: 'cat-1',
	source: 'cat-3',
	seed: 'cat-4',
	snapshot: 'cat-2',
	exposure: 'cat-6',
	macro: 'cat-5',
	test: 'cat-7',
	unit_test: 'cat-8'
};

/** The colour token of a resource type; types without one are neutral. */
export const typeTone = (type: string): string => TYPE_TONES[type] ?? 'muted';

export function typePlural(type: string): string {
	return TYPE_PLURAL[type] ?? type.charAt(0).toUpperCase() + type.slice(1) + 's';
}

/** First word of a dbt command, e.g. "build" for "build -s +orders". */
export function commandVerb(command: string): string {
	return command.trim().replace(/^dbt\s+/, '').split(/\s+/)[0] ?? '';
}
