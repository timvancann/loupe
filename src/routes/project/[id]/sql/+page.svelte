<script lang="ts">
	// The SQL workbench: the draft, the running query and its result live in the app store per
	// project (SqlSession), so they survive navigation and a query finishes while you are away.
	// Queries run outside the dbt lock (ruling 6), so they work during a build; Cancel stops one.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { untrack } from 'svelte';
	import { api, SHOW_CANCELLED, type QueryHistoryEntry, type RefName } from '#lib/api.ts';
	import { sqlHref } from '#lib/paths.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge, formatDuration } from '#lib/format.ts';
	import { rowCount, toCsv } from '#lib/table.ts';
	import AskSql from '#lib/components/sql/AskSql.svelte';
	import SqlEditor from '#lib/components/sql/SqlEditor.svelte';
	import ResultTable from '#lib/components/common/ResultTable.svelte';
	import SplitPane from '#lib/components/common/SplitPane.svelte';
	import CodeView from '#lib/components/common/CodeView.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	const pid = $derived(Number(page.params.id));
	const s = $derived(app.sqlSession(pid));
	let refs = $state.raw<RefName[]>([]);
	let history = $state.raw<QueryHistoryEntry[]>([]);

	/** "SQL" edits; "Compiled" shows what dbt sends for the draft. */
	let view = $state<'sql' | 'compiled'>('sql');
	let compiled = $state<{ sql: string; text: string | null; error: string | null } | null>(null);
	let compiling = $state(false);

	const sql = $derived(s.draft);
	const setSql = (v: string) => (s.draft = v);
	const run = () => { if (app.dbtReady) return s.run(); };
	const cancel = () => s.cancel((e) => app.error(e));

	// the running query's elapsed time, ticking while it runs
	let now = $state(Date.now());
	$effect(() => {
		if (!s.running) return;
		now = Date.now();
		const t = setInterval(() => (now = Date.now()), 100);
		return () => clearInterval(t);
	});
	const elapsed = $derived(s.startedAt != null ? Math.max(0, now - s.startedAt) : 0);

	const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
	const mod = isMac ? 'Cmd' : 'Ctrl';
	/** a first query to click on an empty page: the first model */
	const example = $derived.by(() => {
		const r = refs.find((x) => x.kind === 'ref');
		return r ? `select * from {{ ref('${r.name}') }}` : null;
	});

	$effect(() => {
		const id = pid;
		api.listRefs(id).then((r) => (refs = r), (e) => app.error(e));
	});
	// on open, and whenever a query ends (also one that ended while the page was closed)
	$effect(() => {
		void s.finished;
		const id = pid;
		api.queryHistory(id).then((h) => id === pid && (history = h), (e) => app.error(e));
	});
	$effect(() => {
		app.crumbs = [];
	});
	// Hand-offs ("Query failing rows", "Open in SQL") open this page with ?sql=: put it in the
	// draft once, then drop it from the URL so a reload doesn't overwrite the edits.
	$effect(() => {
		const draft = s.pendingDraft;
		if (draft) {
			s.pendingDraft = null;
			view = 'sql';
			untrack(() => s.seed(draft.sql, draft.from, (e) => app.error(e)));
			return;
		}
		const seed = page.url.searchParams.get('sql');
		if (!seed) return;
		const from = page.url.searchParams.get('from');
		untrack(() => s.seed(seed, from, (e) => app.error(e)));
		view = 'sql';
		goto(sqlHref(pid), { replace: true, reset: false });
	});
	// the Compiled view follows the draft while it is open
	$effect(() => {
		if (view === 'compiled' && sql.trim() && compiled?.sql !== sql && !compiling) compile();
	});

	async function compile() {
		const text = sql;
		compiling = true;
		try {
			compiled = { sql: text, text: await api.compileSql(pid, text), error: null };
		} catch (e) {
			if (String(e) !== SHOW_CANCELLED) compiled = { sql: text, text: null, error: String(e) };
		} finally {
			compiling = false;
		}
	}

	async function copyCsv() {
		const result = s.result;
		if (!result) return;
		try {
			await navigator.clipboard.writeText(toCsv(result.columns, result.rows));
			app.notify(`Copied ${result.rows.length} rows as CSV`);
		} catch (e) {
			app.error(e);
		}
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && s.running && !app.paletteOpen) {
			cancel();
			e.preventDefault();
		}
	}
</script>

<svelte:window {onkeydown} />

<!-- Editor and history on top, results in a bottom panel across the full width. -->
<SplitPane key="sql" initial={0.45}>
	{#snippet top()}
		<div class="page">
			<div class="main">
				<!-- the editor stays mounted under the Compiled view, keeping its undo history -->
				<div class="editor" class:hidden={view === 'compiled'}>
					<SqlEditor adapter={app.detail?.adapter?.toLowerCase() ?? ''} bind:value={() => sql, setSql} {refs} onrun={run} />
				</div>
				{#if view === 'compiled'}
					<div class="editor compiled" aria-readonly="true">
						<span class="ro muted">read-only, edit on the SQL side</span>
						{#if compiling && !compiled?.text}
							<Skeleton rows={4} label="Compiling" />
						{:else if compiled?.error}
							<pre class="err mono">{compiled.error}</pre>
						{:else if compiled?.text}
							<CodeView code={compiled.text} links={false} />
						{:else}
							<EmptyState title="Nothing to compile" hint="Write a query on the SQL side first." />
						{/if}
					</div>
				{/if}
				<div class="bar">
					<div class="seg" role="group" aria-label="View">
						<button class:on={view === 'sql'} onclick={() => (view = 'sql')}>SQL</button>
						<button class:on={view === 'compiled'} onclick={() => (view = 'compiled')} title="The SQL dbt sends, with ref() and source() resolved">Compiled</button>
					</div>
					{#key pid}
						<AskSql {pid} hasDraft={!!sql.trim()} useDraft={(draft) => {
							view = 'sql';
							void s.seed(draft.sql, draft.title, (e) => app.error(e));
						}} />
					{/key}
					{#if s.running}
						<button class="primary" onclick={cancel}>Cancel <kbd>Esc</kbd></button>
						<span class="muted num"><StatusGlyph status="running" size={10} /> running {formatDuration(elapsed / 1000)}</span>
					{:else}
						<button class="primary" onclick={run} disabled={!app.dbtReady || !sql.trim()}>Run on {app.targetName} <kbd>{mod} Enter</kbd></button>
					{/if}
					<label class="limit"><span class="muted">limit</span><input type="number" min="1" max="100000" bind:value={s.limit} /></label>
					<span class="muted">runs on {app.detail?.adapter ?? 'the warehouse'}</span>
				</div>
			</div>
			<aside>
				<h2>History</h2>
				<div class="list">
					{#each history as q, i (i)}
						<button class="q" onclick={() => ((view = 'sql'), setSql(q.sql))} title={q.sql}>
							<span class="qsql mono">{q.sql}</span>
							<span class="meta muted num">
								<span>{formatAge(q.ranAt, app.now)}</span>
								{#if q.elapsedMs != null}<span>{formatDuration(q.elapsedMs / 1000)}</span>{/if}
								{#if q.rows != null}
									<span title={q.truncated ? 'The rows filled the limit, so there may be more' : undefined}
										>{q.rows}{q.truncated ? '+' : ''} {q.rows === 1 && !q.truncated ? 'row' : 'rows'}</span
									>
								{:else}
									<span class="failed"><StatusGlyph status="error" size={9} /> failed</span>
								{/if}
							</span>
						</button>
					{:else}
						<div class="empty">No queries yet</div>
					{/each}
				</div>
			</aside>
		</div>
	{/snippet}
	{#snippet bottom()}
		<div class="rhead">
			<h2>Results</h2>
			{#if s.running}
				<span class="muted num">running {formatDuration(elapsed / 1000)}{s.result ? ', showing the previous rows' : ''}</span>
			{:else if s.cancelled && s.result}
				<span class="muted">Query cancelled, showing the previous rows</span>
			{:else if s.result && !s.error}
				<span class="muted num">elapsed {formatDuration(s.result.elapsedMs / 1000)}, {rowCount(s.result)}</span>
				<span class="muted hint">click a cell, Shift-click for a range, <kbd>{mod} C</kbd> copies, <kbd>Shift {mod} C</kbd> with headers</span>
				<button class="csv" onclick={copyCsv} disabled={!s.result.rows.length}>Copy as CSV</button>
			{/if}
		</div>
		<div class="result">
			{#if s.running && !s.result}
				<Skeleton rows={8} label="Running query" />
			{:else if s.error && !s.running}
				<pre class="err mono">{s.error}</pre>
			{:else if s.cancelled && !s.running && !s.result}
				<EmptyState title="Query cancelled" shortcut={{ keys: `${mod} Enter`, label: 'runs it again' }} />
			{:else if s.result}
				<div class="rows" class:stale={s.running} aria-busy={s.running}>
					<ResultTable result={s.result} />
				</div>
			{:else if s.seededFrom}
				<EmptyState title="Query from {s.seededFrom}" shortcut={{ keys: `${mod} Enter`, label: 'to run' }} />
			{:else}
				<EmptyState
					title="No results yet"
					hint="Write SQL with ref() and source() in the editor above. Rows show up here."
					shortcut={{ keys: `${mod} Enter`, label: 'runs the query' }}
					action={example ? { label: `Try ${example}`, onclick: () => (setSql(example), run()) } : null}
				/>
			{/if}
		</div>
	{/snippet}
</SplitPane>

<style>
	.page {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.editor {
		flex: 1;
		min-height: 0;
		border-bottom: 1px solid var(--border);
	}
	.editor.hidden {
		display: none;
	}
	/* read-only: a muted background and a label, so it doesn't pass for the editor */
	.compiled {
		position: relative;
		background: var(--bg);
		overflow: auto;
	}
	.compiled :global(*) {
		cursor: default;
	}
	.ro {
		position: sticky;
		top: 0;
		float: right;
		z-index: 1;
		margin: 6px 10px 0 0;
		padding: 1px 6px;
		font-size: var(--fs-11);
		border: 1px solid var(--border);
		border-radius: 4px;
		background: var(--surface);
	}
	.rows {
		height: 100%;
		transition: opacity 0.15s;
	}
	.rows.stale {
		opacity: 0.45;
		pointer-events: none;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		padding: 6px 16px;
	}
	.bar .muted {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.rhead {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 6px 16px;
		border-bottom: 1px solid var(--border);
	}
	.rhead h2 {
		font-size: var(--fs-13);
		padding: 0;
	}
	.rhead .hint {
		font-size: var(--fs-12);
	}
	.csv {
		margin-left: auto;
	}
	.limit {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.limit input {
		width: 72px;
	}
	.result {
		flex: 1;
		min-height: 0;
	}
	.err {
		color: var(--err);
		padding: 12px 16px;
		margin: 0;
		white-space: pre-wrap;
	}
	aside {
		width: 260px;
		flex: none;
		border-left: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		min-height: 0;
	}
	h2 {
		font-size: var(--fs-13);
		padding: 10px 12px 6px;
	}
	.list {
		overflow-y: auto;
		flex: 1;
		padding: 0 4px;
	}
	.q {
		display: flex;
		flex-direction: column;
		gap: 2px;
		width: 100%;
		text-align: left;
		border: none;
		border-bottom: 1px solid var(--border-subtle);
		background: none;
		height: auto;
		padding: 6px 8px;
	}
	.q:hover {
		background: var(--raised);
	}
	.qsql {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		max-width: 100%;
	}
	.meta {
		display: flex;
		gap: 10px;
		font-size: var(--fs-11);
	}
	.failed {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--err);
	}
</style>
