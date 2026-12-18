// The SQL page's state for one project: the draft, the running query and its outcome. It lives
// in the app store (app.sqlSession), so leaving the page neither drops a result nor loses a
// running query: the query finishes into this object and the page picks it up on return.
import { api, SHOW_CANCELLED, type QueryResult } from '#lib/api.ts';

export class SqlSession {
	pendingDraft = $state.raw<{ sql: string; from: string } | null>(null);
	draft = $state('');
	limit = $state(100);
	/** the last finished query's rows; kept (dimmed) while a new query runs */
	result = $state.raw<QueryResult | null>(null);
	error = $state<string | null>(null);
	cancelled = $state(false);
	/** Date.now() when the running query started, or null when none runs */
	startedAt = $state<number | null>(null);
	/** the test (or other source) a seeded query came from, until the first run */
	seededFrom = $state<string | null>(null);
	/** bumped when a query ends, so an open page reloads the history */
	finished = $state(0);

	#run = 0;
	#cancelRequested = false;

	constructor(readonly projectId: number) {}

	get running() {
		return this.startedAt != null;
	}

	async run() {
		const sql = this.draft;
		if (!sql.trim()) return;
		// a new query replaces the running one (the backend cancels it)
		const run = ++this.#run;
		this.startedAt = Date.now();
		this.cancelled = false;
		this.#cancelRequested = false;
		try {
			const r = await api.runSql(this.projectId, sql, this.limit);
			if (run !== this.#run) return;
			this.result = r;
			this.error = null;
			this.seededFrom = null;
		} catch (e) {
			if (run !== this.#run) return; // replaced by a newer query, which owns the state
			if (String(e) === SHOW_CANCELLED) this.cancelled = this.#cancelRequested;
			else {
				this.error = String(e);
				this.result = null;
			}
		} finally {
			if (run === this.#run) this.startedAt = null;
			this.finished++;
		}
	}

	cancel(onError: (e: unknown) => void) {
		this.#cancelRequested = true;
		api.cancelShow(this.projectId, 'sql').catch(onError);
	}

	/**
	 * A hand-off ("Open in SQL", "Query failing rows") replaces the draft. An edited draft the
	 * history doesn't have yet is kept there first, so it can be clicked back.
	 */
	async seed(sql: string, from: string | null, onError: (e: unknown) => void) {
		const old = this.draft.trim();
		this.draft = sql;
		this.seededFrom = from;
		if (old && old !== sql.trim()) await api.saveQuery(this.projectId, old).catch(onError);
		this.finished++;
	}
}
