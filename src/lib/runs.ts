// Run helpers for the runs list and the run page: duration against the usual, the failures
// block, and which follow-up actions a run offers.

import type { NodeResult, RunDetail, RunSummary } from './api';
import { isImported } from './sources';

const seconds = (r: RunSummary): number | null => {
	if (!r.startedAt || !r.finishedAt) return null;
	const s = (Date.parse(r.finishedAt) - Date.parse(r.startedAt)) / 1000;
	return Number.isFinite(s) && s >= 0 ? s : null;
};

export function median(xs: number[]): number | null {
	if (!xs.length) return null;
	const s = [...xs].sort((a, b) => a - b);
	const m = s.length >> 1;
	return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/** How much longer (positive) or shorter this run took than the median of the 10 runs of the same
 * command and source before it, as a fraction (0.4 is 40% longer). Null without a finished run
 * to compare or a duration of its own. `runs` is newest first, as listRuns returns them. */
export function durationDelta(runs: RunSummary[], run: RunSummary, window = 10): number | null {
	const own = seconds(run);
	if (own == null || run.status === 'cancelled') return null;
	const at = run.startedAt ?? '';
	const before = runs
		.filter((x) => x.id !== run.id && x.command === run.command && x.source === run.source && x.status !== 'cancelled' && (x.startedAt ?? '') < at)
		.map(seconds)
		.filter((s): s is number => s != null)
		.slice(0, window);
	const m = median(before);
	if (m == null || m <= 0) return null;
	return own / m - 1;
}

/** "+40%" or "-12%"; null when within 10% of the usual, which isn't worth a word. */
export function formatDelta(d: number | null): string | null {
	if (d == null || Math.abs(d) < 0.1) return null;
	const pct = Math.round(d * 100);
	return `${pct > 0 ? '+' : ''}${pct}%`;
}

export const FAILED = ['error', 'fail', 'runtime error'];
export const isFailure = (s: string) => FAILED.includes(s) || s === 'warn';

// Lines dbt (and the warehouse) put before the actual cause.
const HEADER = /^(database|compilation|runtime|dependency|parsing|internal)\s+error\s+in\s+\w+\s+\S+(\s+\(.*\))?:?$|^(failure|warning)\s+in\s+\w+\s+\S+(\s+\(.*\))?:?$/i;
const CODE_AT = /^compiled\s+(code|sql)\s+at\s+\S+$/i;
const LOCATION = /^error\s+line\s+\d+\s+at\s+position\s+\d+$/i;
// "000904 (42000): ", "SQL compilation error:", "Database Error:"
const PREFIXES = [
	/^\d{3,6}\s+\(\w+\):\s*/,
	/^sql\s+compilation\s+error:?\s*/i,
	/^(database|compilation|runtime)\s+error:?\s*/i,
	// "Warning in model stg_payments: 2 payments ..." (ruling 22)
	/^warning\s+in\s+\w+\s+[\w.]+\s*(\([^)]*\))?:\s*/i
];

/** The first line of an error message that says what went wrong, past dbt's "Database Error in
 * model x (path)" header, the warehouse's error code and the position. The first non-empty line
 * when nothing is left; empty for no message. */
export function firstCause(message: string | null | undefined): string {
	const lines = (message ?? '').split('\n').map((l) => l.trim()).filter(Boolean);
	for (const raw of lines) {
		if (HEADER.test(raw) || CODE_AT.test(raw)) continue;
		let l = raw;
		for (let changed = true; changed; ) {
			changed = false;
			for (const p of PREFIXES) {
				const next = l.replace(p, '');
				if (next !== l) [l, changed] = [next, true];
			}
		}
		l = l.trim();
		if (!l || LOCATION.test(l)) continue;
		return l;
	}
	return lines[0] ?? '';
}

// What dbt says when a test fails, which tells nothing the row count doesn't.
const GENERIC = /^(error|fail(ure|ed)?|warn(ing)?|got \d+ results?, configured to (fail|warn) if .*)$/i;

/** A one-line reason for a failed node: the cause of its error, or for a test with a generic
 * message (or none) "3 failing rows". */
export function failureLine(r: { message: string | null; failures: number | null }): string {
	const cause = firstCause(r.message);
	if (r.failures != null && r.failures > 0 && (!cause || GENERIC.test(cause)))
		return `${r.failures} failing ${r.failures === 1 ? 'row' : 'rows'}`;
	return cause;
}

export interface FailureRow {
	result: NodeResult;
	/** One line: what went wrong. */
	cause: string;
	/** The whole message, for expanding in place; empty when the cause already says it all. */
	full: string[];
	/** The run's nodes skipped because of this one. */
	skipped: NodeResult[];
}

/** One row per errored, failed or warned node, failures before warnings, then by completion. */
export function failureRows(run: RunDetail): FailureRow[] {
	const rank = (s: string) => (s === 'warn' ? 1 : 0);
	const byId = new Map(run.results.map((r) => [r.uniqueId, r]));
	return run.results
		.filter((r) => isFailure(r.status))
		.sort((a, b) => rank(a.status) - rank(b.status) || (a.completedAt ?? '').localeCompare(b.completedAt ?? '') || a.name.localeCompare(b.name))
		.map((r) => {
			const cause = failureLine(r);
			const all = (r.message ?? '').split('\n').filter((l) => l.trim());
			// nothing to expand when the message is the cause, or only dbt's generic "Error" (ruling 22)
			const full = (all.length === 1 && all[0].trim() === cause) || all.every((l) => GENERIC.test(l.trim())) ? [] : all;
			const skipped = (run.skippedDownstream[r.uniqueId] ?? []).map((id) => byId.get(id)).filter((x): x is NodeResult => !!x);
			return { result: r, cause, full, skipped };
		});
}

/** Whether the run page opens on its failures. */
export const opensOnFailures = (run: RunDetail) =>
	run.summary.status === 'error' || run.results.some((r) => isFailure(r.status));

/** `dbt retry` re-runs the failures of the last invocation in the project's target folder, so it
 * only applies to the newest local run, and only when that run failed. */
export function canRetry(runs: RunSummary[], run: RunSummary): boolean {
	if (isImported(run) || run.status !== 'error') return false;
	const newest = runs.filter((r) => !isImported(r)).sort((a, b) => b.id - a.id)[0];
	return newest?.id === run.id;
}

/** Reproducing a node from an imported run: build it here, deferring to the prod artifacts. */
export const reproduceCommand = (r: NodeResult, deferPath: string) =>
	`build -s ${selectorFor(r)} --defer --state ${quote(deferPath)}`;

const selectorFor = (r: NodeResult) => {
	const parts = r.uniqueId.split('.');
	// source.<pkg>.<source>.<table> selects as source:<source>.<table>
	if (r.resourceType === 'source' && parts.length >= 4) return `source:${parts.slice(2).join('.')}`;
	return r.name;
};

const quote = (s: string) => (/^[\w./-]+$/.test(s) ? s : `'${s.replaceAll("'", `'\\''`)}'`);

/** The run's log lines about a node: the lines of its events, continuation lines included, by the
 * node each line came with. Runs stored before loupe kept that fall back to lines naming its id. */
export function logLinesFor(run: Pick<RunDetail, 'log' | 'logNodes'>, uniqueId: string): string[] {
	if (run.logNodes.length === run.log.length && run.log.length)
		return run.log.filter((_, i) => run.logNodes[i] === uniqueId);
	return run.log.filter((l) => l.includes(uniqueId));
}

/** "Rebuild failed and downstream": the failed nodes of a local run and everything below them,
 * from loupe's copy of that run's state. Null when the copy is gone or the run didn't fail. */
export function rebuildCommand(run: RunDetail): string | null {
	if (isImported(run.summary) || run.summary.status !== 'error' || !run.statePath) return null;
	return `build -s result:error+ result:fail+ --state ${quote(run.statePath)}`;
}
