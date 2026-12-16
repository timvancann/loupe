import type { NodeHistoryEntry } from './api';
import { formatDuration } from './format';
import { median } from './runs';

// Small assets can finish in milliseconds. One decimal in seconds would hide the trend.
export function assetDuration(seconds: number | null): string {
	if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return '—';
	if (seconds > 0 && seconds < 0.001) return '<1 ms';
	if (seconds < 1) return Math.round(seconds * 1000) + ' ms';
	return formatDuration(seconds);
}

function hasTiming(row: NodeHistoryEntry): row is NodeHistoryEntry & { executionTime: number } {
	return row.status !== 'skipped' && row.executionTime != null && Number.isFinite(row.executionTime) && row.executionTime >= 0;
}

/** The store returns newest first. Only the chart reads left to right in time. */
export function assetHistory(history: NodeHistoryEntry[], picked: string | null) {
	const available = new Set(history.map((h) => h.source));
	const sources = ['prod', ...[...available].filter((s) => s !== 'prod' && s !== 'local').sort(), 'local']
		.filter((s) => available.has(s));
	const timed = new Set(history.filter(hasTiming).map((h) => h.source));
	const source = picked && available.has(picked) ? picked : sources.find((s) => timed.has(s)) ?? sources[0];
	const rows = history.filter((h) => h.source === source);
	const bars = rows.filter(hasTiming).reverse().map((h) => ({
		runId: h.runId, value: h.executionTime, status: h.status, command: h.command, at: h.completedAt ?? h.runStartedAt
	}));
	return { sources, source, rows, bars, median: median(bars.map((b) => b.value)) };
}
