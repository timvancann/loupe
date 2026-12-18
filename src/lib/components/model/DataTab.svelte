<script lang="ts" module>
	import type { QueryResult } from '#lib/api.ts';
	// The last preview per node and limit is kept for the session.
	const cache = new Map<string, { context: string; result: QueryResult }>();
	const LIMITS = [100, 500, 1000] as const;
	let limit = $state<(typeof LIMITS)[number]>(100);
</script>

<script lang="ts">
	import { api, SHOW_CANCELLED, type NodeDetail } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { previewContext, previewMatches } from '#lib/preview.ts';
	import { formatDuration } from '#lib/format.ts';
	import { openSql } from '#lib/openSql.ts';
	import { sqlDraft } from '#lib/sqlDraft.ts';
	import { rowCount, toCsv } from '#lib/table.ts';
	import ResultTable from '#lib/components/common/ResultTable.svelte';
	import CodeView from '#lib/components/common/CodeView.svelte';
	import SplitPane from '#lib/components/common/SplitPane.svelte';

	let { node, pid }: { node: NodeDetail; pid: number } = $props();
	const code = $derived(node.compiledCode ?? node.rawCode);
	/** one cached preview per node and row limit */
	const key = $derived(`${pid}\u0000${node.uniqueId}\u0000${limit}`);
	const target = $derived(app.detail?.target ?? app.detail?.defaultTarget ?? null);
	const deferPath = $derived(app.detail?.deferEnabled ? app.detail.deferPath : null);
	const context = $derived(previewContext(key, node, target, deferPath, app.version, app.environmentRevision));
	let result = $state.raw<QueryResult | null>(null);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let request = 0;

	$effect(() => {
		const saved = cache.get(key);
		result = saved?.context === context ? saved.result : null;
		error = null;
		loading = false;
		return () => { request++; };
	});

	async function preview() {
		const seq = ++request;
		const started = context;
		loading = true;
		error = null;
		try {
			const r = await api.preview(pid, node.uniqueId, limit);
			if (seq !== request || started !== context) return;
			if (!previewMatches(r, node, target, deferPath)) {
				result = null;
				error = 'The project changed during preview. Refresh the project before previewing again.';
				return;
			}
			cache.set(key, { context: started, result: r });
			result = r;
		} catch (e) {
			if (seq === request && started === context && String(e) !== SHOW_CANCELLED) error = String(e);
		} finally {
			if (seq === request) loading = false;
		}
	}

	async function copyCsv() {
		if (!result) return;
		try {
			await navigator.clipboard.writeText(toCsv(result.columns, result.rows));
			app.notify(`Copied ${result.rows.length} rows as CSV`);
		} catch (e) {
			app.error(e);
		}
	}
</script>

{#snippet results()}
	<div class="bar">
		{#if loading}
			<button class="primary" onclick={() => api.cancelShow(pid, 'preview').catch((e) => app.error(e))}>Cancel</button>
		{:else}
			<button class="primary" onclick={preview}>{result ? 'Preview again' : 'Preview'}</button>
		{/if}
		<label class="limit">
			<span class="muted">limit</span>
			<select bind:value={limit} disabled={loading}>
				{#each LIMITS as l (l)}<option value={l}>{l}</option>{/each}
			</select>
		</label>
		<span class="muted">Target {target ?? 'unknown'} · {app.detail?.adapter ?? 'warehouse'}</span>
		{#if result}<span class="muted num">elapsed {formatDuration(result.elapsedMs / 1000)}, {rowCount(result)}</span>{/if}
		<span class="end">
			{#if result}<button onclick={copyCsv} disabled={!result.rows.length}>Copy as CSV</button>{/if}
			<button onclick={() => openSql(pid, node, 'relation', limit)} title={sqlDraft(node, 'relation') ?? ''}>Select all in SQL</button>
		</span>
	</div>
	{#if error}
		<pre class="err mono">{error}</pre>
	{:else if result}
		<div class="stamp muted" title={result.deferPath ?? undefined}>
			{new Date(result.ranAt).toLocaleString()} · {result.deferPath ? 'Deferred' : 'No defer'} ·
			{result.relation ? 'Indexed relation ' + result.relation : node.uniqueId}
		</div>
		<div class="body"><ResultTable {result} /></div>
	{:else}
		<div class="empty">Data is fetched only on request, since it queries the warehouse.</div>
	{/if}
{/snippet}

<!-- The SQL being previewed on top, results in a bottom panel across the full width. -->
<div class="tab">
	{#if code}
		<SplitPane key="data" initial={0.4}>
			{#snippet top()}
				<div class="label muted">
					{node.compiledCode ? 'Compiled SQL' : 'Source'}
					{#if node.compiledCode}
						{#if node.compiledStale} · stale{/if}
						<button class="small ghost" onclick={() => openSql(pid, node, 'compiled', limit)}>Open in SQL</button>
					{/if}
				</div>
				<div class="code"><CodeView {code} /></div>
			{/snippet}
			{#snippet bottom()}{@render results()}{/snippet}
		</SplitPane>
	{:else}
		{@render results()}
	{/if}
</div>

<style>
	.tab {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.stamp {
		padding: 4px 16px;
		font-size: var(--fs-12);
		overflow-wrap: anywhere;
	}
	.bar {
		flex-wrap: wrap;
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 16px;
		border-bottom: 1px solid var(--border);
	}
	.limit {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.end {
		margin-left: auto;
		display: flex;
		gap: 8px;
	}
	.label {
		padding: 6px 16px 2px;
		font-size: var(--fs-12);
	}
	.code {
		flex: 1;
		min-height: 0;
	}
	.body {
		flex: 1;
		min-height: 0;
	}
	.err {
		color: var(--err);
		padding: 12px 16px;
		white-space: pre-wrap;
		margin: 0;
	}
</style>
