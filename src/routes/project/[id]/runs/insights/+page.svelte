<script lang="ts">
	// Insights (ruling 12): per node over the last 14 days, from one source (prod when there is
	// one): what got slower than the 14 days before, what flips between passing and failing, what
	// fails, and where the time goes. Source and sort live in the URL.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type Insights } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatDuration, formatAge } from '#lib/format.ts';
	import { FLAKY_WINDOW, INSIGHT_SORTS, NOISE, formatBytes, formatCount, sortCounts, sortInsights, type InsightSort } from '#lib/insights.ts';
	import { insightsHref, nodeHref, runResultHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';
	import QueryId from '#lib/components/runs/QueryId.svelte';

	const pid = $derived(Number(page.params.id));
	const asked = $derived(page.url.searchParams.get('source') ??
		(app.historySource[pid] === 'all' ? null : app.historySource[pid] ?? null));
	const sort = $derived.by((): InsightSort => {
		const s = page.url.searchParams.get('sort');
		return INSIGHT_SORTS.some((x) => x.id === s) ? (s as InsightSort) : 'slower';
	});
	let data = $state.raw<Insights | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		app.crumbs = [{ label: 'Insights', href: insightsHref(pid, asked ?? undefined) }];
	});
	$effect(() => {
		void app.version;
		const id = pid;
		const src = asked;
		api.getInsights(id, src).then(
			(d) => {
				if (id === pid && src === asked) {
					if (src && d.source === src) app.historySource[id] = src;
					data = d;
					error = null;
				}
			},
			(e) => (error = String(e))
		);
	});

	function set(p: { source?: string; sort?: InsightSort }) {
		const q = new URLSearchParams(page.url.search);
		if (p.source) q.set('source', p.source);
		if (p.sort) q.set('sort', p.sort);
		goto(`${insightsHref(pid)}?${q}`, { replace: true, reset: false });
	}

	const counts = $derived(data ? sortCounts(data.nodes) : null);
	const rows = $derived(data ? sortInsights(data.nodes, sort) : []);
	const current = $derived(INSIGHT_SORTS.find((s) => s.id === sort)!);
	const pct = (x: number) => `${Math.round(x * 100)}%`;
	const change = (c: number | null) => (c == null ? 'new' : Math.abs(c) < NOISE ? 'steady' : `${c > 0 ? '+' : ''}${pct(c)}`);
	const failedRuns = (n: { failRate: number; runs: number }) => Math.round(n.failRate * n.runs);
</script>

<div class="page">
	<div class="bar">
		<h1>Insights</h1>
		{#if data && data.sources.length > 1}
			<div class="seg" role="group" aria-label="Source">
				{#each data.sources as s (s)}
					<button class:on={data.source === s} onclick={() => set({ source: s })}>{s}</button>
				{/each}
			</div>
		{:else if data}
			<span class="chip">{data.source}</span>
		{/if}
		{#if data}<span class="muted">Last 14 days, against the 14 days before</span>{/if}
	</div>
	<div class="tabs" role="tablist" aria-label="Sort">
		{#each INSIGHT_SORTS as s (s.id)}
			<button role="tab" aria-selected={sort === s.id} class:on={sort === s.id} onclick={() => set({ sort: s.id })}
				>{s.label}{#if counts} <span class="num muted">{counts[s.id]}</span>{/if}</button
			>
		{/each}
	</div>
	<p class="ranks muted">{current.ranks}.</p>
	{#if error && !data}
		<EmptyState title="Could not compute insights" hint={error} />
	{:else if !data}
		<Skeleton rows={10} label="Computing insights" />
	{:else if !data.nodes.length}
		<EmptyState title="No results in the last 14 days" hint="Insights read node results from {data.source === 'local' ? 'runs in loupe' : `runs imported from ${data.source}`}. Run a build, or sync a location from Runs." />
	{:else if !rows.length}
		<EmptyState title={current.label} hint={current.empty} />
	{:else}
		<div class="scroll">
			<table class="grid">
				<thead>
					<tr>
						<th></th>
						<th>Node</th>
						{#if sort === 'slower'}
							<th class="right">Median now</th>
							<th class="right">14 days before</th>
							<th class="right">Change</th>
						{:else if sort === 'flaky'}
							<th class="right"><span class="explain" title="How often the status flipped between passing and failing in the newest {FLAKY_WINDOW} results: pass, fail, pass is 2 flips. Warnings count as passing.">Flips</span></th>
							<th class="right">Fail rate</th>
						{:else if sort === 'failing'}
							<th class="right">Fail rate</th>
							<th class="right">Failed</th>
						{:else}
							<th class="right">Total time</th>
							<th class="right">Median</th>
							<th class="right">Rows</th>
							<th class="right">Bytes</th>
							<th>Last query</th>
						{/if}
						<th class="right">Runs</th>
						<th>Last result</th>
					</tr>
				</thead>
				<tbody>
					{#each rows as n (n.uniqueId)}
						<tr>
							<td class="g"><TypeGlyph type={n.resourceType} /></td>
							<td><a href={nodeHref(pid, n.uniqueId)}>{n.name}</a></td>
							{#if sort === 'slower'}
								<td class="num right">{formatDuration(n.medianSecs)}</td>
								<td class="num right muted">{formatDuration(n.prevMedianSecs)}</td>
								<!-- the runs list's style: slower in the warn colour, faster muted; the sign says which -->
								<td class="num right chg" class:slower={n.change != null && n.change >= NOISE} class:muted={n.change == null || n.change < NOISE}>{change(n.change)}</td>
							{:else if sort === 'flaky'}
								<td class="num right strong">{n.flips}</td>
								<td class="num right">{pct(n.failRate)}</td>
							{:else if sort === 'failing'}
								<td class="num right strong">{pct(n.failRate)}</td>
								<td class="num right">{failedRuns(n)} of {n.runs}</td>
							{:else}
								<td class="num right strong">{formatDuration(n.totalSecs)}</td>
								<td class="num right">{formatDuration(n.medianSecs)}</td>
								<td class="num right">{formatCount(n.cost.rowsAffected) ?? ''}</td>
								<td class="num right">{formatBytes(n.cost.bytes) ?? ''}</td>
								<td>{#if n.cost.queryId}<QueryId id={n.cost.queryId} />{/if}</td>
							{/if}
							<td class="num right">{n.runs}</td>
							<td>
								{#if n.lastRunId != null}
									<a class="last" href={runResultHref(pid, n.lastRunId, n.uniqueId)}
										><StatusGlyph status={n.lastStatus} /> <span>{n.lastStatus}{#if n.lastAt}<span class="muted num">, {formatAge(n.lastAt, app.now)}</span>{/if}</span></a
									>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 16px;
		padding: 12px 16px 8px;
	}
	h1 {
		font-size: var(--fs-15);
		font-weight: 600;
	}
	.ranks {
		margin: 0;
		padding: 6px 16px;
		font-size: var(--fs-12);
	}
	.explain {
		text-decoration: underline dotted;
		cursor: help;
	}
	.tabs .num {
		margin-left: 4px;
	}
	.scroll {
		flex: 1;
		overflow: auto;
	}
	td.g,
	th:first-child {
		width: 28px;
		padding-left: 16px;
	}
	.right {
		text-align: right;
	}
	.strong {
		font-weight: 600;
	}
	.chg.slower {
		color: var(--warn);
	}
	.last {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--text);
	}
</style>
