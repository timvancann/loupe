// Reducer for live run state, one per project. The backend owns run state; the UI only merges
// what it is sent. Protocol (plan ruling 9): subscribe to run-update first, then fetch activeRun,
// and drop updates whose seq is at or below what we already hold for that run.

import type { LiveRun, RunSummary, RunUpdate, Status } from './api';

export const LOG_CAP = 500;

export interface LiveState {
	runId: number;
	seq: number;
	summary: RunSummary;
	nodes: Record<string, Status>;
	log: string[];
	finished: boolean;
	/** ms timestamp when we saw the run finish, for the 10 s result hold. */
	finishedAt: number | null;
}

export function fromSnapshot(snap: LiveRun): LiveState {
	return {
		runId: snap.summary.id,
		seq: snap.seq,
		summary: snap.summary,
		nodes: { ...snap.nodes },
		log: snap.logTail.slice(-LOG_CAP),
		finished: false,
		finishedAt: null
	};
}

/** Merge an activeRun snapshot. Keeps `prev` when it is the same run and at least as new. */
export function applySnapshot(prev: LiveState | null, snap: LiveRun | null): LiveState | null {
	if (!snap) return prev;
	if (prev && prev.runId === snap.summary.id && prev.seq >= snap.seq) return prev;
	if (prev && prev.runId > snap.summary.id) return prev;
	return fromSnapshot(snap);
}

/** Merge one batch. Returns `prev` unchanged (same reference) when the update is stale. */
export function applyUpdate(prev: LiveState | null, u: RunUpdate, now = Date.now()): LiveState | null {
	if (prev && u.runId < prev.runId) return prev;
	if (prev && u.runId === prev.runId && u.seq <= prev.seq) return prev;
	const same = prev && prev.runId === u.runId;
	const nodes = same ? { ...prev.nodes, ...u.nodes } : { ...u.nodes };
	const log = same ? [...prev.log, ...u.log] : [...u.log];
	return {
		runId: u.runId,
		seq: u.seq,
		summary: u.summary,
		nodes,
		log: log.length > LOG_CAP ? log.slice(-LOG_CAP) : log,
		finished: u.finished,
		finishedAt: u.finished ? now : null
	};
}

export interface Progress {
	done: number;
	total: number | null;
	errors: number;
}

export function progress(s: LiveState): Progress {
	let done = 0;
	let errors = 0;
	for (const st of Object.values(s.nodes)) {
		if (st !== 'running' && st !== 'queued') done++;
		if (st === 'error' || st === 'fail') errors++;
	}
	return { done, total: s.summary.total, errors };
}

/** Status of a node in the active (or just finished) run, if it is part of it. */
export function liveNodeStatus(s: LiveState | null | undefined, uniqueId: string): Status | null {
	return s?.nodes[uniqueId] ?? null;
}

/** True while the run is going, or within `holdMs` after it finished. */
export function isShowing(s: LiveState | null | undefined, now = Date.now(), holdMs = 10_000): boolean {
	if (!s) return false;
	if (!s.finished) return true;
	return s.finishedAt != null && now - s.finishedAt < holdMs;
}

export function activeChangeBuild(active: Record<number, LiveState>) {
	return Object.values(active).find(r => r.summary.changeBuild)?.summary;
}

/** One project can have multiple queued runs. A newer ID must never hide an
 * earlier run's final event, or let a late list/snapshot resurrect it. */
export class RunQueue {
	active: Record<number, LiveState> = {};
	#finished = new Set<number>();
	#last: LiveState | null = null;

	get showing() {
		const runs = Object.values(this.active);
		return runs.find(r => r.summary.status === 'running') ?? runs[0] ?? this.#last;
	}

	hasFinished(id: number) {
		return this.#finished.has(id);
	}

	update(u: RunUpdate) {
		if (this.hasFinished(u.runId)) return false;
		const prev = this.active[u.runId] ?? null;
		const next = applyUpdate(prev, u);
		if (!next || next === prev) return false;
		if (next.finished) {
			this.#finished.add(u.runId);
			this.#last = next;
			delete this.active[u.runId];
		} else this.active[u.runId] = next;
		return true;
	}

	restore(snapshot: LiveRun | null, list: RunSummary[]) {
		for (const summary of list) {
			if (summary.source !== 'local' || !['queued', 'running'].includes(summary.status)) continue;
			if (!this.hasFinished(summary.id) && !this.active[summary.id])
				this.active[summary.id] = fromSnapshot({ summary, seq: -1, nodes: {}, logTail: [] });
		}
		if (!snapshot || this.hasFinished(snapshot.summary.id)) return;
		const id = snapshot.summary.id;
		const next = applySnapshot(this.active[id] ?? null, snapshot);
		if (next) this.active[id] = next;
	}
}
