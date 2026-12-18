<script lang="ts">
	import RuleTarget from './RuleTarget.svelte';
	import { api, type NodeDetail, type NodeHistoryEntry } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { runResultHref, sqlHref } from '#lib/paths.ts';
	import { failureLine, firstCause } from '#lib/runs.ts';
	import { assetDuration, assetHistory, ranges, type RangeDays } from '#lib/nodeHistory.ts';
	import { formatAge, formatTime } from '#lib/format.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import OneHopStrip from './OneHopStrip.svelte';
	import SourceFreshness from './SourceFreshness.svelte';
	import DurationChart from './DurationChart.svelte';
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
	const assetId = $derived(node.uniqueId);
	const picked = $derived(app.historySource[pid] === 'all' ? null : app.historySource[pid] ?? null);

	// `?test=<id>` (a test opened from search or a run): that test opened, marked and in view.
	const marked = $derived(page.url.searchParams.get('test'));
	$effect(() => {
		const id = marked;
		if (!id || !node.tests.some((t) => t.uniqueId === id)) return;
		untrack(() => openTests.add(id));
		tick().then(() => document.querySelector(`[data-test="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' }));
	});

	$effect(() => {
		void pid;
		void assetId;
		history = null;
		resetView();
	});

	$effect(() => {
		void app.version;
		let current = true;
		api.nodeHistory(pid, assetId).then(
			(rows) => { if (current) history = rows; },
			(e) => {
				if (!current) return;
				history = [];
				app.error(e);
			}
		);
		return () => { current = false; };
	});

	let range = $state<RangeDays>(30);
	let zoom = $state<number | null>(null);
	let visible = $state(30);
	const minute = $derived(Math.floor(app.now / 60000));
	const trend = $derived.by(() => {
		void minute;
		return assetHistory(history ?? [], picked, range, untrack(() => app.now), zoom);
	});

	function resetView(day: number | null = null) {
		zoom = day;
		visible = 30;
	}
</script>

<div class="scroll">
<OneHopStrip {node} {pid} />
<div class="cols">
	<div>
		<h2>Description</h2>
		<p class:muted={!node.description}>{node.description || 'No description.'}</p>
		{#if node.rules.length}
			<details class="rules">
				<summary>Constraints and relationships · {node.rules.length}</summary>
				{#each node.rules as rule}
					<div>
						<span class="chip">{rule.testId ? 'Relationship test' : rule.kind.replaceAll('_', ' ')}</span>
						<span class="mono">{rule.columns.join(', ')}</span>
						{#if rule.detail}<span class="mono muted">{rule.detail}</span>{/if}
						<RuleTarget {rule} {pid} />
					</div>
				{/each}
			</details>
		{/if}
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
		<section class="history" aria-label="Asset run history">
			<div class="history-head">
				<h2>Run duration</h2>
				{#if trend.sources.length > 1}
					<label class="muted">History from
						<select value={trend.source} onchange={(e) => { app.historySource[pid] = e.currentTarget.value; resetView(); }}>
							{#each trend.sources as source}
								<option value={source}>{source}</option>
							{/each}
						</select>
					</label>
				{:else if trend.source}
					<span class="chip" class:prod={trend.source === 'prod'}>{trend.source}</span>
				{/if}
			</div>
			{#if !history}
				<Skeleton rows={4} label="Loading recent runs" />
			{:else if history.length}
				<div class="period">
					{#if zoom != null}
						<button onclick={() => resetView()}>← Back to {range ? range + 'd' : 'All'}</button>
						<strong>{new Date(zoom).toLocaleDateString()}</strong>
					{:else}
						<div class="seg" role="group" aria-label="Duration range">
							{#each ranges as days}
								<button class:on={range === days} aria-pressed={range === days} onclick={() => { range = days; resetView(); }}>{days ? days + 'd' : 'All'}</button>
							{/each}
						</div>
					{/if}
					<span class="muted">{trend.points.length} of {trend.rows.length} timed</span>
				</div>
				{#if trend.points.length}
					<div class="summary num" title="Median and P95 use successful runs. Trend compares the median with the preceding period of equal length.">
						<span>Latest <strong>{assetDuration(trend.points.at(-1)?.value ?? null)}</strong></span>
						<span>Median <strong>{assetDuration(trend.median)}</strong></span>
						<span>P95 <strong>{assetDuration(trend.p95)}</strong></span>
						{#if trend.change != null}
							<span>Trend <strong class:slower={trend.change > 0} class:faster={trend.change < 0}>{trend.change > 0 ? '+' : ''}{trend.change}%</strong></span>
						{/if}
					</div>
					<DurationChart {trend} href={(id) => runResultHref(pid, id, node.uniqueId)} zoom={resetView} />
				{:else if !trend.rows.length}
					<p class="muted">No {trend.source} runs in this period. <button onclick={() => { range = 0; resetView(); }}>Show all runs</button></p>
				{:else}
					<p class="muted">No dated durations recorded for this asset in these {trend.source} runs.</p>
				{/if}
				{#key [trend.source, range, zoom].join('/')}
					<div class="recent">
						<table class="grid" aria-label="{trend.source} runs in selected period">
							<tbody>
								{#each trend.rows.slice(0, visible) as h (h.runId)}
									{@const at = h.completedAt ?? h.runStartedAt}
									<tr>
										<td><StatusGlyph status={h.status} /></td>
										<td class="mono cmd" title={h.command}><a href={runResultHref(pid, h.runId, node.uniqueId)}>{h.command}</a></td>
										<td class="num">{h.status === 'skipped' ? '—' : assetDuration(h.executionTime)}</td>
										<td class="muted num" title={formatTime(at)}>{formatAge(at, app.now) || '—'}</td>
									</tr>
								{/each}
							</tbody>
						</table>
						{#if visible < trend.rows.length}
							<button onclick={() => (visible += 30)}>Show more runs</button>
						{/if}
					</div>
				{/key}
			{:else}
				<p class="muted">Not run yet</p>
			{/if}
		</section>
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
		{#if node.dbtScore}<div class="gap"><ScoreSection score={node.dbtScore} /></div>{/if}
	</div>
</div>
</div>

<style>
	.rules { margin: 12px 0; overflow-wrap: anywhere; }
	.rules summary { cursor: pointer; font-weight: 600; }
	.rules div { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; margin-top: 6px; }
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
	.tlabel {
		font-size: var(--fs-11);
	}
	.history {
		margin-bottom: 20px;
	}
	.history-head, .summary, .period {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 6px 14px;
		margin-bottom: 10px;
	}
	.history-head h2 {
		margin: 0 auto 0 0;
	}
	.slower { color: var(--warn); }
	.faster { color: var(--ok); }
	.period, .summary, .history-head label {
		font-size: var(--fs-12);
	}
	.history-head select {
		color: var(--text);
		margin-left: 4px;
	}
	.recent {
		max-height: calc(5 * var(--table-row));
		overflow-y: auto;
	}
	td {
		white-space: nowrap;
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
