<script lang="ts">
	import { api, type NodeDetail, type NodeHistoryEntry } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { runResultHref, sqlHref } from '#lib/paths.ts';
	import { failureLine, firstCause } from '#lib/runs.ts';
	import { formatAge, formatDuration } from '#lib/format.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import OneHopStrip from './OneHopStrip.svelte';
	import SourceFreshness from './SourceFreshness.svelte';
	import RunBars from '#lib/components/common/RunBars.svelte';
	import KeyValues from '#lib/components/common/KeyValues.svelte';
	import MetaList from '#lib/components/common/MetaList.svelte';
	import ScoreSection from './ScoreSection.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { tick, untrack } from 'svelte';
	import { page } from '$app/state';

	let { node, pid }: { node: NodeDetail; pid: number } = $props();
	const openTests = new SvelteSet<string>();
	const toggleTest = (id: string) => (openTests.has(id) ? openTests.delete(id) : openTests.add(id));
	// null while the node's first answer is out: no "Not run yet", nor the previous node's runs
	let history = $state.raw<NodeHistoryEntry[] | null>(null);
	let historyOf = '';

	// `?test=<id>` (a test opened from search or a run): that test opened, marked and in view.
	const marked = $derived(page.url.searchParams.get('test'));
	$effect(() => {
		const id = marked;
		if (!id || !node.tests.some((t) => t.uniqueId === id)) return;
		untrack(() => openTests.add(id));
		tick().then(() => document.querySelector(`[data-test="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' }));
	});

	$effect(() => {
		void app.version;
		const id = node.uniqueId;
		if (id !== historyOf) {
			historyOf = id;
			history = null;
		}
		api.nodeHistory(pid, id).then(
			(h) => id === node.uniqueId && (history = h),
			(e) => (id === node.uniqueId && (history = []), app.error(e))
		);
	});

	/** local runs only, oldest first: prod durations aren't comparable with local ones */
	const bars = $derived(
		(history ?? [])
			.filter((h) => h.executionTime != null && h.source === 'local')
			.map((h) => ({ runId: h.runId, value: h.executionTime!, status: h.status, command: h.command }))
			.reverse()
	);
</script>

<div class="scroll">
<OneHopStrip {node} {pid} />
<div class="cols">
	<div>
		<h2>Description</h2>
		<p class:muted={!node.description}>{node.description || 'No description.'}</p>
		{#if node.config.length}
			<h2>Configuration</h2>
			<div class="configbox"><KeyValues entries={node.config} /></div>
		{/if}
		{#if Object.keys(node.meta).length}
			<h2>Meta</h2>
			<div class="metabox"><MetaList meta={node.meta} /></div>
		{/if}
	</div>
	<div>
		{#if node.source}<SourceFreshness {node} {pid} />{/if}
		<h2>Tests</h2>
		<ul>
			{#each node.tests as t (t.uniqueId)}
				{@const failing = t.status === 'fail' || t.status === 'error'}
				{@const open = openTests.has(t.uniqueId)}
				{@const line = failureLine(t)}
				{@const query = t.failingRowsSql ?? t.compiledSql?.trim() ?? null}
				<li class:marked={marked === t.uniqueId} data-test={t.uniqueId} aria-current={marked === t.uniqueId ? 'true' : undefined}>
					<StatusGlyph status={app.liveStatus(t.uniqueId) ?? t.status ?? 'never'} />
					<button class="ghost tname mono" aria-expanded={open} onclick={() => toggleTest(t.uniqueId)} title="{open ? 'Hide' : 'Show'} details of {t.name}">
						<span class="chev" aria-hidden="true">{open ? '▾' : '▸'}</span>
						<span class="ellipsis">{t.name}</span>
					</button>
					<span class="tstatus num" class:muted={!failing} class:tfail={failing}>{failing && t.failures ? `${t.failures} failing ${t.failures === 1 ? 'row' : 'rows'}` : (t.status ?? 'not run')}</span>
				</li>
				{#if open}
					<li class="tdetail">
						<!-- ruling 22: a generic message ("Error") says nothing the failing rows count does not -->
						{#if t.message && line === firstCause(t.message)}<pre class="tmsg mono" class:tfail={failing}>{t.message}</pre>{/if}
						<div class="tfacts muted">
							{#if t.column}<span>column <span class="mono">{t.column}</span></span>{/if}
							{#if t.lastRunId != null}<a href={runResultHref(pid, t.lastRunId, t.uniqueId)}>run #{t.lastRunId}</a>{:else}<span>not run yet</span>{/if}
						</div>
						{#if Object.keys(t.meta).length}<div class="tmeta"><MetaList meta={t.meta} /></div>{/if}
						{#if t.compiledSql}
							<div class="muted tlabel">SQL from the current compile</div>
							<pre class="tsql mono">{t.compiledSql.trim()}</pre>
						{:else if t.compiledSqlMissing}
							<div class="muted">{t.compiledSqlMissing}</div>
						{/if}
						{#if query && t.kind === 'data'}
							<div>
								<a class="btn" href={sqlHref(pid, query, t.name)} title={t.failingRowsSql ? 'Opens a query for the rows this test flags' : 'Opens the compiled test SQL'}
									>Query failing rows</a
								>
							</div>
						{/if}
					</li>
				{/if}
			{:else}
				<li class="muted">No tests</li>
			{/each}
		</ul>
		<h2 class="gap">Recent runs</h2>
		{#if !history}
			<Skeleton rows={4} label="Loading recent runs" />
		{:else if history.length}
			{#if bars.length > 1}
				<div class="muted barlabel">Duration of local runs{history.some((h) => h.source !== 'local') ? ', the list below also has synced ones' : ''}</div>
				<RunBars {bars} href={(id) => runResultHref(pid, id, node.uniqueId)} />
			{/if}
			<table class="grid">
				<tbody>
					{#each history as h (h.runId)}
						<tr>
							<td><StatusGlyph status={h.status} /></td>
							<td class="mono cmd" title={h.command}><a href={runResultHref(pid, h.runId, node.uniqueId)}>{h.command}</a>{#if h.source !== 'local'} <span class="chip prod">{h.source}</span>{/if}</td>
							<td class="num">{formatDuration(h.executionTime)}</td>
							<td class="muted num">{formatAge(h.completedAt, app.now)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{:else}
			<p class="muted">Not run yet</p>
		{/if}
		{#if node.dbtScore}<div class="gap"><ScoreSection score={node.dbtScore} /></div>{/if}
	</div>
</div>
</div>

<style>
	.scroll {
		overflow-y: auto;
		flex: 1;
		min-height: 0;
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: 32px;
		padding: 16px;
		align-content: start;
	}
	.configbox {
		margin-bottom: 20px;
	}
	h2 {
		margin-bottom: 6px;
	}
	.gap {
		margin-top: 20px;
	}
	p {
		margin: 0 0 20px;
		max-width: 60ch;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--row);
		min-width: 0;
	}
	/* the test you came for: a filled row, its name in bold */
	li.marked {
		background: var(--raised);
		border-radius: var(--radius);
	}
	li.marked .tname {
		font-weight: 600;
	}
	.tname {
		flex: 1;
		min-width: 0;
		display: flex;
		justify-content: flex-start;
		padding: 0 4px;
		margin-left: -4px;
		color: var(--text);
		font-weight: 400;
		text-align: left;
	}
	.tname[aria-expanded='true'] {
		background: var(--raised);
	}
	.tstatus {
		flex: none;
		white-space: nowrap;
	}
	.tfail {
		color: var(--err);
	}
	li.tdetail {
		display: flex;
		flex-direction: column;
		align-items: stretch;
		gap: 6px;
		height: auto;
		padding: 2px 0 10px 22px;
	}
	.tmsg,
	.tsql {
		margin: 0;
		white-space: pre-wrap;
		word-break: break-word;
	}
	.tsql {
		padding: 6px 8px;
		background: var(--raised);
		border-radius: 4px;
		max-height: 200px;
		overflow: auto;
	}
	.tfacts {
		display: flex;
		gap: 12px;
		flex-wrap: wrap;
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
	.metabox {
		margin-bottom: 20px;
	}
	.chev {
		flex: none;
		width: 12px;
		color: var(--muted);
	}
	.tlabel,
	.barlabel {
		font-size: var(--fs-11);
	}
	.barlabel {
		margin-bottom: 4px;
	}
	.cols table.grid {
		width: 100%;
	}
	td {
		white-space: nowrap;
	}
	td.cmd .chip {
		margin-left: 6px;
	}
	td.cmd {
		max-width: 0;
		width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	td:first-child {
		width: 20px;
	}
	@media (max-width: 960px) {
		.cols {
			gap: 20px;
		}
	}
</style>
