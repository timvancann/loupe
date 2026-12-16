// Formatting for durations, ages and timestamps. All numbers render with tabular figures in CSS.

/** 14.2s under a minute, 3:12 under an hour, 1:02:03 above. */
export function formatDuration(seconds: number | null | undefined): string {
	if (seconds == null || !Number.isFinite(seconds)) return '';
	if (seconds < 59.95) return `${seconds.toFixed(1)}s`;
	const total = Math.round(seconds);
	const h = Math.floor(total / 3600);
	const m = Math.floor((total % 3600) / 60);
	const s = total % 60;
	const pad = (n: number) => String(n).padStart(2, '0');
	return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** A dbt-score with one decimal, rounded down so a 9.97 never reads as a perfect 10.0. */
export function formatScore(score: number | null | undefined): string {
	if (score == null || !Number.isFinite(score)) return '';
	return (Math.floor(score * 10 + 1e-9) / 10).toFixed(1);
}

/** StatusGlyph word for a dbt-score rule result: OK passes, ERR is an error, anything else warns. */
export function scoreRuleStatus(result: string): 'pass' | 'error' | 'warn' {
	const r = result.toUpperCase();
	return r === 'OK' ? 'pass' : r === 'ERR' || r === 'ERROR' ? 'error' : 'warn';
}

/** "just now", "4 min ago", "2h ago", "3d ago", then a date. */
export function formatAge(iso: string | null | undefined, now = Date.now()): string {
	if (!iso) return '';
	const t = Date.parse(iso);
	if (Number.isNaN(t)) return '';
	const s = Math.max(0, (now - t) / 1000);
	if (s < 45) return 'just now';
	if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
	if (s < 86400) return `${Math.round(s / 3600)}h ago`;
	if (s < 30 * 86400) return `${Math.round(s / 86400)}d ago`;
	return new Date(t).toLocaleDateString();
}

/** A span such as a freshness limit, in formatAge's units: "30 min", "24h", "2d". */
export function formatSpan(secs: number): string {
	if (secs >= 2 * 86400 && secs % 86400 === 0) return `${secs / 86400}d`;
	if (secs >= 3600) return `${Math.round(secs / 3600)}h`;
	return `${Math.max(1, Math.round(secs / 60))} min`;
}

/** Seconds between two ISO timestamps (end defaults to now). */
export function secondsBetween(start: string | null | undefined, end?: string | null, now = Date.now()): number | null {
	if (!start) return null;
	const a = Date.parse(start);
	const b = end ? Date.parse(end) : now;
	if (Number.isNaN(a) || Number.isNaN(b)) return null;
	return Math.max(0, (b - a) / 1000);
}

/** A config or meta value on one line: strings bare, lists comma-joined, objects as
 * `{key: value, ...}`. */
export function formatValue(v: unknown): string {
	if (v == null) return '';
	if (Array.isArray(v)) return v.map((x) => (x !== null && typeof x === 'object' ? formatValue(x) : String(x))).join(', ');
	if (typeof v === 'object')
		return `{${Object.entries(v as Record<string, unknown>)
			.map(([k, x]) => `${k}: ${Array.isArray(x) ? `[${formatValue(x)}]` : formatValue(x)}`)
			.join(', ')}}`;
	return String(v);
}

export function formatTime(iso: string | null | undefined): string {
	if (!iso) return '';
	const d = new Date(iso);
	return Number.isNaN(d.getTime()) ? '' : d.toLocaleString();
}
