<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type NodeResult, type RunDetail, type RunSummary } from '#lib/api.ts';
	import { runMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { runCrumbs } from '#lib/stores/crumbs.ts';
	import { formatDuration, formatTime, secondsBetween } from '#lib/format.ts';
	import { formatCounts } from '#lib/status.ts';
	import { deltas as computeDeltas } from '#lib/timeline.ts';
	import { isImported, previousRun } from '#lib/sources.ts';
	import { nodeHref, parseRunView, runHref, runResultHref, runsHref, runViewHref, sqlHref, type RunTab, type RunView } from '#lib/paths.ts';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';
	import { canRetry, failureRows, logLinesFor, opensOnFailures, rebuildCommand, reproduceCommand } from '#lib/runs.ts';
	import { SvelteSet } from 'svelte/reactivity';
	import type { ResultsFilter } from '#lib/components/runs/ResultsTable.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import FailureTrace from '#lib/components/runs/FailureTrace.svelte';
	import Investigate from '#lib/components/runs/Investigate.svelte';
	import Timeline from '#lib/components/runs/Timeline.svelte';
	import ResultsTable from '#lib/components/runs/ResultsTable.svelte';
	import LogView from '#lib/components/runs/LogView.svelte';
	import CompareView from '#lib/components/runs/CompareView.svelte';

	const pid = $derived(Number(page.params.id));
	const runId = $derived(Number(page.params.runId));
	let run = $state.raw<RunDetail | null>(null);
	let runs = $state.raw<RunSummary[]>([]);
	let previous = $state.raw<NodeResult[]>([]);
	let error = $state<string | null>(null);

	const live = $derived(app.active[pid]?.[runId] ?? null);

	$effect(() => {
		void app.version;
		const id = runId;
		api.getRun(id).then(
			async (r) => {
				if (id !== runId) return;
				run = r;
				error = null;
				// previous run of the same command and source, for the timeline's delta and Retry;
				// without them the page still shows the run
				try {
					const list = await api.listRuns(pid);
					if (id !== runId) return;
					runs = list;
					const prev = previousRun(list, r.summary);
					previous = prev ? (await api.getRun(prev.id)).results : [];
				} catch (e) {
					if (id === runId) app.error(e);
				}
			},
			(e) => (error = String(e))
		);
	});
	// While the run goes, its node results are fetched again every 1.5 s (the light
	// live_results), so the timeline and the results fill in live. The parsed log, up to 5000
	// lines, is fetched whole only while the Log tab is open, every 3 s. A failed refresh shows a
	// notice and the poll keeps trying.
	const going = $derived(!!live && !live.finished);
	let livePaused = $state<string | null>(null);
	const logOpen = $derived(page.url.searchParams.get('tab') === 'log');
	$effect(() => {
		if (!going) {
			livePaused = null;
			return;
		}
		const id = runId;
		const withLog = logOpen;
		const still = () => id === runId && !!app.active[pid]?.[id];
		const refresh = async () => {
			try {
				if (withLog) {
					const r = await api.getRun(id);
					if (still()) run = r;
				} else {
					const results = await api.liveResults(id);
					if (still() && results && run) run = { ...run, results };
				}
				livePaused = null;
			} catch (e) {
				if (still()) livePaused = String(e);
			}
		};
		const t = setInterval(refresh, withLog ? 3000 : 1500);
		return () => clearInterval(t);
	});
	$effect(() => {
		app.crumbs = runCrumbs(pid, runId);
	});

	const s = $derived(live?.summary ?? run?.summary ?? null);
	const imported = $derived(!!s && isImported(s));
	// imported runs have a log when dagster-dbt left dbt.log next to the artifacts
	const hasLog = $derived(!imported || !!run?.logLines.length);

	// Tab and node live in the URL (ruling 4): deep links and back/forward keep them.
	const view = $derived(parseRunView(page.url.searchParams));
	// a page opened on a live run keeps its tab when the run finishes, instead of jumping to the
	// failures' Results
	let pinned = $state<{ runId: number; tab: RunTab } | null>(null);
	$effect(() => {
		if (going && !view.tab && pinned?.runId !== runId) pinned = { runId, tab: 'timeline' };
	});
	const tab = $derived.by((): RunTab => {
		const keep = pinned?.runId === runId ? pinned.tab : null;
		const t = view.tab ?? keep ?? (!going && run && opensOnFailures(run) ? 'results' : 'timeline');
		return !hasLog && t === 'log' ? 'timeline' : t;
	});
	const selected = $derived(view.node);
	const tabs = $derived<RunTab[]>(hasLog ? ['timeline', 'results', 'log', 'compare'] : ['timeline', 'results', 'compare']);
	const TAB_LABEL: Record<RunTab, string> = { timeline: 'Timeline', results: 'Results', log: 'Log', compare: 'Compare' };
	function setView(v: RunView) {
		goto(runViewHref(pid, runId, v), { replace: true, reset: false });
	}
	const setTab = (t: RunTab) => setView({ tab: t, node: selected });

	// Number keys switch tabs (keys.ts).
	$effect(() => {
		app.page = { model: false, codeTab: false, tabs: true, handle: (a) => a.type === 'tab' && tabs[a.index] && setTab(tabs[a.index]) };
		return () => {
			app.page = null;
		};
	});

	const deltas = $derived(run ? computeDeltas(run.results, previous) : new Map<string, number>());
	const names = $derived(new Map((run?.results ?? []).map((r) => [r.uniqueId, r.name])));
	const log = $derived(live ? live.log : (run?.log ?? []));
	const scoped = $derived(selected ? (run?.results.find((r) => r.uniqueId === selected) ?? null) : null);
	// a live log has no node per line yet: lines naming the node until the run is stored
	const shownLog = $derived(tab === 'log' && scoped ? logLinesFor({ log, logNodes: live && !live.finished ? [] : (run?.logNodes ?? []) }, scoped.uniqueId) : log);

	const finished = $derived(!live || live.finished);
	const failures = $derived(run && finished ? failureRows(run) : []);
	const retry = $derived(!!s && finished && canRetry(runs, s));
	const rebuild = $derived(run && finished ? rebuildCommand(run) : null);
	const deferPath = $derived(app.detail?.deferPath ?? null);
	const expanded = new SvelteSet<string>();
	let resultsFilter = $state<ResultsFilter>('all');

	async function start(command: string) {
		const id = await app.run(command);
		if (id != null) goto(runHref(pid, id));
	}
	/** Puts a command in the command bar to look at and edit before running it. */
	/** A failing test's rows in SQL: the query its model page offers (the test's failing-rows
	 * query, else its compiled SQL). */
	async function queryFailingRows(testUid: string) {
		try {
			const t = await api.getNode(pid, testUid);
			const parent = t.testOf ? await api.getNode(pid, t.testOf) : null;
			const info = parent?.tests.find((x) => x.uniqueId === testUid);
			const sql = info?.failingRowsSql ?? info?.compiledSql?.trim() ?? null;
			if (sql) goto(sqlHref(pid, sql, info!.name));
			else app.notify(info?.compiledSqlMissing ?? 'No compiled SQL for this test yet: compile the project first.', 'error');
		} catch (e) {
			app.error(e);
		}
	}
	function prefill(command: string) {
		app.commandText = command;
		app.commandEl?.focus();
	}
	function showSkipped() {
		resultsFilter = 'skipped';
		setView({ tab: 'results', node: null });
	}
</script>

{#if error && !run}
	<EmptyState title="Could not open run #{runId}" hint={error} action={{ label: 'Back to all runs', onclick: () => goto(runsHref(pid)) }} />
{:else if !s}
	<Skeleton rows={10} label="Loading run" />
{:else}
	<div class="page">
		<header use:runMenu={s}>
			<h1 class="mono ellipsis">{s.command}</h1>
			<span class="st"><StatusGlyph status={s.status} /> {s.status}</span>
			<span class="num">{formatDuration(secondsBetween(s.startedAt, s.finishedAt, app.now))}</span>
			<span class="muted">{s.target ?? 'unknown target'}</span>
			{#if s.deferred}<span class="chip">deferred</span>{/if}
			{#if imported}<span class="chip prod">{s.source}</span>{/if}
			{#if s.gitBranch}<span class="mono muted">{s.gitBranch}</span>{/if}
			{#if run?.gitCommit}<span class="mono muted" title={run.gitCommit}>{run.gitCommit.slice(0, 7)}</span>{/if}
			{#if !imported}
				<span class="acts">
					{#if rebuild}
						<button onclick={() => start(rebuild)} title="dbt {rebuild}: the nodes that errored or failed in this run and everything downstream, from loupe's copy of this run's state">Rebuild failed and downstream</button>
					{/if}
					<!-- always there, hidden when it doesn't apply, so Rerun never moves -->
					<button class:reserve={!retry} disabled={!retry} aria-hidden={!retry} tabindex={retry ? 0 : -1} onclick={() => start('retry')} title="dbt retry: run the nodes that failed or were skipped, as in this run"
						>Retry failed</button
					>
					<button onclick={() => start(s.command)}>Rerun</button>
				</span>
			{/if}
		</header>
		<div class="sub muted">
			<span class="num">{formatCounts(s.counts)}</span>
			{#if s.startedAt}<span>started {formatTime(s.startedAt)}</span>{/if}
			{#if imported}<span>Imported from {s.source}{hasLog ? ', with its dbt.log' : ', no log available'}</span>{/if}
			{#if run && s.id === runId && s.projectId === pid && !going && !['running', 'queued'].includes(s.status)}
				{#key runId}<Investigate {pid} {runId} />{/key}
			{/if}
			{#if going && livePaused}<span class="paused" role="status"><StatusGlyph status="warn" size={10} /> Live updates paused: {livePaused}, retrying</span>{/if}
		</div>
		{#if failures.length}
			<section class="failures" aria-label="Failures">
				<div class="failure-heading">
					<h2>Failures <span class="muted num">{failures.length}</span></h2>
					{#if run && run.summary.id === runId && s.projectId === pid && !['running', 'queued'].includes(s.status)}
						{#key runId}<FailureTrace run={run.summary} {failures} />{/key}
					{/if}
				</div>
				<div class="flist">
					{#each failures as f (f.result.uniqueId)}
						{@const r = f.result}
						{@const open = expanded.has(r.uniqueId)}
						<div class="frow">
							<div class="fhead">
								<StatusGlyph status={r.status} />
								<TypeGlyph type={r.resourceType} />
								<a class="fname mono ellipsis" href={runResultHref(pid, runId, r.uniqueId)}>{r.name}</a>
								<span class="muted">{r.status}</span>
								{#if f.skipped.length}
									<button class="ghost skipped num" onclick={showSkipped} title="Skipped downstream of {r.name}: {f.skipped.map((x) => x.name).join(', ')}"
										>skipped {f.skipped.length} downstream</button
									>
								{/if}
								<span class="acts">
									<a class="btn" href={nodeHref(pid, r.uniqueId)}>Open {r.resourceType === 'unit_test' ? 'unit test' : r.resourceType}</a>
									{#if r.resourceType === 'test'}
										<button onclick={() => queryFailingRows(r.uniqueId)} title="Opens a query for the rows this test flags in SQL">Query failing rows</button>
									{/if}
									{#if hasLog}<button onclick={() => setView({ tab: 'log', node: r.uniqueId })}>Show log lines</button>{/if}
									{#if imported && deferPath}
										<button onclick={() => prefill(reproduceCommand(r, deferPath))} title="Puts a build of it here, deferring to {deferPath}, in the command bar">Reproduce locally</button>
									{/if}
								</span>
							</div>
							{#if f.cause}
								<div class="msg mono" data-kind={r.status === 'warn' ? 'warn' : 'error'}>
									{#if open}
										<pre>{f.full.join('\n')}</pre>
										<button class="ghost more" aria-expanded="true" onclick={() => expanded.delete(r.uniqueId)}>Show less</button>
									{:else}
										<span class="ellipsis cause" title={f.cause}>{f.cause}</span>
										{#if f.full.length}<button class="ghost more" aria-expanded="false" aria-label="Show the whole message" title="Show the whole message" onclick={() => expanded.add(r.uniqueId)}>…</button>{/if}
									{/if}
								</div>
							{/if}
						</div>
					{/each}
				</div>
			</section>
		{/if}
		<div class="tabs" role="tablist" aria-label="Run views">
			{#each tabs as t, i (t)}
				<button role="tab" title="Press {i + 1}" id="runtab-{t}" aria-selected={tab === t} aria-controls="runpanel" tabindex={tab === t ? 0 : -1} class:on={tab === t} onclick={() => setTab(t)}
					>{TAB_LABEL[t]}</button
				>
			{/each}
		</div>
		<div class="panel" id="runpanel" role="tabpanel" aria-labelledby="runtab-{tab}">
		{#if tab === 'compare' && run && s}
			<CompareView {pid} run={s} results={run.results} {runs} />
		{:else if tab === 'timeline' && run && (going || run.results.length)}
			<Timeline
				results={run.results}
				criticalPath={run.criticalPath}
				{deltas}
				{pid}
				costs={run.costs}
				now={going ? app.now : null}
				{selected}
				onpick={(id) => setView({ tab: 'timeline', node: id })}
				onlog={hasLog ? (id) => setView({ tab: 'log', node: id }) : null}
				onresults={(id) => setView({ tab: 'results', node: id })}
			/>
		{:else if tab !== 'log' && run && !run.results.length && going}
			<Skeleton rows={6} label="Waiting for the first node" />
		{:else if tab !== 'log' && run && !run.results.length}
			<EmptyState
				title="No node results"
				hint={s.status === 'cancelled' ? 'The run was cancelled before any node finished.' : 'This command ran no models, seeds, snapshots or tests. Its log has what it did.'}
				action={hasLog ? { label: 'Open the log', onclick: () => setTab('log') } : null}
			/>
		{:else if tab === 'results' && run}
			<ResultsTable results={run.results} {pid} criticalPath={run.criticalPath} costs={run.costs} {selected} bind:filter={resultsFilter} onpick={(id) => setView({ tab: 'results', node: selected === id ? null : id })} />
			{#if selected}
				<div class="back">
					<button onclick={() => setTab('timeline')}>Show in timeline</button>
					{#if hasLog}<button onclick={() => setView({ tab: 'log', node: selected })}>Show log lines</button>{/if}
				</div>
			{/if}
		{:else if tab === 'log' && run?.logLines?.length}
			<LogView lines={run.logLines} {names} node={selected} onnode={(id) => setView({ tab: 'log', node: id })} />
		{:else if tab === 'log'}
			{#if scoped}
				<div class="scope muted">
					<span>Lines about <span class="mono">{scoped.name}</span>, {shownLog.length} of {log.length}</span>
					<button onclick={() => setView({ tab: 'log', node: null })}>Show all lines</button>
				</div>
			{/if}
			{#if shownLog.length}
				<pre class="log mono">{shownLog.join('\n')}</pre>
			{:else if live && !live.finished}
				<Skeleton rows={6} label="Waiting for dbt output" />
			{:else}
				<EmptyState title={scoped ? `No lines about ${scoped.name}` : 'No log stored'} hint={scoped ? 'dbt logged no event for this node.' : 'dbt wrote no output for this run.'} />
			{/if}
		{/if}
		</div>
	</div>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	header {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 12px 16px 2px;
		min-width: 0;
	}
	h1 {
		font-size: var(--fs-15);
		font-weight: 600;
		flex: 0 1 auto;
	}
	.st {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	header .acts {
		margin-left: auto;
		display: flex;
		gap: 8px;
		flex: none;
	}
	.sub {
		flex-wrap: wrap;
		align-items: center;
		display: flex;
		gap: 16px;
		padding: 0 16px 8px;
	}
	.paused {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--warn);
	}
	.failures {
		padding: 4px 16px 8px;
		border-bottom: 1px solid var(--border);
	}
	.failure-heading {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.failures h2 {
		margin-bottom: 4px;
	}
	.flist {
		max-height: 40vh;
		overflow-y: auto;
	}
	.frow {
		padding: 6px 0;
	}
	.frow + .frow {
		border-top: 1px solid var(--border-subtle);
	}
	.fhead {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		white-space: nowrap;
	}
	.fname {
		min-width: 0;
		flex: 0 1 auto;
	}
	.fhead .acts {
		margin-left: auto;
		display: flex;
		gap: 8px;
		flex: none;
	}
	a.btn {
		display: inline-flex;
		align-items: center;
		height: 24px;
		padding: 0 8px;
		border: 1px solid var(--border);
		border-radius: 4px;
		color: var(--text);
	}
	a.btn:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.panel {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.reserve {
		visibility: hidden;
	}
	.skipped {
		height: auto;
		padding: 0 4px;
		color: var(--muted);
		font-weight: 400;
		text-decoration: underline dotted;
	}
	.msg {
		display: flex;
		align-items: flex-start;
		gap: 6px;
		margin: 4px 0 0 22px;
		min-width: 0;
	}
	.msg pre {
		margin: 0;
		flex: 1;
		white-space: pre-wrap;
		word-break: break-word;
		color: inherit;
	}
	.cause {
		min-width: 0;
	}
	.more {
		flex: none;
		height: 18px;
		padding: 0 6px;
		color: var(--muted);
		font-weight: 400;
	}
	.msg[data-kind='error'] {
		color: var(--err);
	}
	.msg[data-kind='warn'] {
		color: var(--warn);
	}
	.scope {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 16px 0;
	}
	.log {
		flex: 1;
		overflow: auto;
		margin: 0;
		padding: 12px 16px;
		white-space: pre-wrap;
		word-break: break-word;
	}
	.back {
		display: flex;
		gap: 8px;
		padding: 8px 16px;
		border-top: 1px solid var(--border);
	}
</style>
