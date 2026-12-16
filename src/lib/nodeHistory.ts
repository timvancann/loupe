import type { NodeHistoryEntry } from './api';
import { formatDuration } from './format';
import { median } from './runs';
import { statusKind } from './status';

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

const DAY = 86400000;
export const ranges = [7, 30, 90, 0] as const;
export type RangeDays = typeof ranges[number];

function percentile(sorted: number[], fraction: number) {
	const index = fraction * (sorted.length - 1);
	const lo = Math.floor(index);
	return sorted[lo] + (sorted[Math.ceil(index)] - sorted[lo]) * (index - lo);
}

function dateOf(h: NodeHistoryEntry) {
	return Date.parse(h.completedAt ?? h.runStartedAt ?? '');
}

function daily(points: { time: number; value: number; status: string }[]) {
	const byDay = new Map<number, { values: number[]; errors: number }>();
	for (const point of points) {
		const day = new Date(point.time).setHours(0, 0, 0, 0);
		const bucket = byDay.get(day) ?? { values: [] as number[], errors: 0 };
		bucket.values.push(point.value);
		if (statusKind(point.status) === 'error') bucket.errors++;
		byDay.set(day, bucket);
	}
	return [...byDay].map(([time, { values, errors }]) => {
		values.sort((a, b) => a - b);
		return {
			time, errors, count: values.length, value: percentile(values, 0.5),
			low: percentile(values, 0.1), high: percentile(values, 0.9)
		};
	});
}

/** The store returns newest first. Only the chart reads left to right in time. */
export function assetHistory(history: NodeHistoryEntry[], picked: string | null, days: RangeDays = 0, now = Date.now(), zoom: number | null = null) {
	const available = new Set(history.map((h) => h.source));
	// Keep an explicit filter even if only other sources ran this asset.
	if (picked) available.add(picked);
	const sources = ['prod', ...[...available].filter((s) => s !== 'prod' && s !== 'local').sort(), 'local']
		.filter((s) => available.has(s));
	const timed = new Set(history.filter(hasTiming).map((h) => h.source));
	const source = picked ?? sources.find((s) => timed.has(s)) ?? sources[0];
	const selected = history.filter((h) => h.source === source);
	const start = days ? now - days * DAY : -Infinity;
	const tomorrow = zoom == null ? Infinity : new Date(zoom).setHours(24, 0, 0, 0);
	const rows = selected.filter((h) => {
		if (!days && zoom == null) return true;
		const t = dateOf(h);
		return t >= start && (!days || t <= now) && (zoom == null || (t >= zoom && t < tomorrow));
	});
	const points = rows.filter(hasTiming).reverse().map((h) => ({
		runId: h.runId, value: h.executionTime, status: h.status, command: h.command,
		at: h.completedAt ?? h.runStartedAt, time: dateOf(h)
	})).filter((p) => Number.isFinite(p.time));

	const previous = !days || zoom != null ? null : median(selected.filter(hasTiming).filter((h) => {
		const t = dateOf(h);
		return statusKind(h.status) === 'success' && t >= start - days * DAY && t < start;
	}).map((h) => h.executionTime));

	const successes = points.filter((p) => statusKind(p.status) === 'success');
	const values = successes.map((p) => p.value);
	const groups = zoom == null && points.length > 100 ? daily(points) : [];
	const rolling = groups.length ? [] : successes.map((p, i) => ({
		time: p.time, value: median(values.slice(Math.max(0, i - 6), i + 1))!
	}));
	values.sort((a, b) => a - b);
	const middle = values.length ? percentile(values, 0.5) : null;
	const change = previous != null && previous > 0 && middle != null ? Math.round((middle / previous - 1) * 100) : null;
	return {
		sources, source, rows, points, rolling, previous, change, median: middle,
		p95: values.length ? percentile(values, 0.95) : null,
		days: groups,
		from: zoom ?? (days ? start : points[0]?.time ?? now),
		to: zoom != null ? tomorrow : days ? now : points.at(-1)?.time ?? now
	};
}

export type AssetTrend = ReturnType<typeof assetHistory>;
