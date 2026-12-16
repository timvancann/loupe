<script lang="ts" module>
	export type ResultsFilter = 'all' | 'success' | 'error' | 'warn' | 'skipped';
</script>

<script lang="ts">
	// Per-node results: sortable, filterable by status, error message inline in mono.
	import type { NodeCost, NodeResult } from '#lib/api.ts';
	import { formatDuration } from '#lib/format.ts';
	import { statusKind } from '#lib/status.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { formatBytes, formatCount } from '#lib/insights.ts';
	import { failureLine } from '#lib/runs.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import QueryId from '#lib/components/runs/QueryId.svelte';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';

	let { results, pid, criticalPath, costs = {}, selected = $bindable(null), filter = $bindable('all'), onpick }: {
		results: NodeResult[];
		pid: number;
		criticalPath: string[];
		/** query id, rows and bytes per node (ruling 15); columns show only when some are known */
		costs?: Record<string, NodeCost>;
		selected?: string | null;
		filter?: ResultsFilter;
		onpick: (uniqueId: string) => void;
	} = $props();

	const costList = $derived(Object.values(costs));
	const hasRows = $derived(costList.some((c) => c.rowsAffected != null));
	const hasBytes = $derived(costList.some((c) => c.bytes != null));
	const hasQuery = $derived(costList.some((c) => c.queryId));

	type Key = 'name' | 'status' | 'duration';
	let sort = $state<{ key: Key; desc: boolean }>({ key: 'duration', desc: true });
	let body: HTMLElement | undefined = $state();

	const crit = $derived(new Set(criticalPath));
	const rows = $derived.by(() => {
		const list = filter === 'all' ? [...results] : results.filter((r) => statusKind(r.status) === filter);
		const dir = sort.desc ? -1 : 1;
		return list.sort((a, b) => {
			if (sort.key === 'duration') return dir * ((a.executionTime ?? -1) - (b.executionTime ?? -1));
			if (sort.key === 'status') return dir * a.status.localeCompare(b.status);
			return dir * a.name.localeCompare(b.name);
		});
	});

	function by(key: Key) {
		sort = { key, desc: sort.key === key ? !sort.desc : key === 'duration' };
	}

	$effect(() => {
		if (selected) body?.querySelector(`[data-id="${CSS.escape(selected)}"]`)?.scrollIntoView({ block: 'nearest' });
	});

	const arrow = (k: Key) => (sort.key === k ? (sort.desc ? ' ↓' : ' ↑') : '');
</script>

<div class="wrap">
	<div class="bar">
		<div class="seg" role="group" aria-label="Filter by status">
			{#each ['all', 'success', 'error', 'warn', 'skipped'] as const as f (f)}
				<button class:on={filter === f} onclick={() => (filter = f)}>
					{#if f !== 'all'}<StatusGlyph status={f} size={10} />{/if}
					{f === 'all' ? 'All' : f}
				</button>
			{/each}
		</div>
		<span class="muted num">{rows.length} of {results.length}</span>
	</div>
	<div class="scroll" bind:this={body}>
		<table class="grid">
			<thead>
				<tr>
					<th></th>
					<th><button class="sort" onclick={() => by('name')}>Node{arrow('name')}</button></th>
					<th><button class="sort" onclick={() => by('status')}>Status{arrow('status')}</button></th>
					<th><button class="sort" onclick={() => by('duration')}>Duration{arrow('duration')}</button></th>
					{#if hasRows}<th class="right">Rows</th>{/if}
					{#if hasBytes}<th class="right">Bytes</th>{/if}
					{#if hasQuery}<th>Query</th>{/if}
				</tr>
			</thead>
			<tbody>
				{#each rows as r (r.uniqueId)}
					<!-- ruling 22: a test's generic "Error" reads as its failing rows -->
					{@const msg = r.failures ? failureLine(r) : r.message}
					<!-- rows, bytes and query id only for nodes that ran through -->
					{@const cost = statusKind(r.status) === 'success' ? costs[r.uniqueId] : undefined}
					<tr class="click" class:sel={selected === r.uniqueId} data-id={r.uniqueId} onclick={() => onpick(r.uniqueId)} use:nodeMenu={r}>
						<td class="g"><StatusGlyph status={r.status} /></td>
						<td>
							<span class="name"><TypeGlyph type={r.resourceType} /> <a href={nodeHref(pid, r.uniqueId)} onclick={(e) => e.stopPropagation()}>{r.name}</a>
								{#if crit.has(r.uniqueId)}<span class="chip">critical</span>{/if}</span>
							{#if msg}<div class="msg mono" data-kind={statusKind(r.status)}>{msg}</div>{/if}
						</td>
						<td>{r.status}{#if r.failures}<span class="num fails">, {r.failures} {r.failures === 1 ? 'row' : 'rows'}</span>{/if}</td>
						<td class="num">{formatDuration(r.executionTime)}</td>
						{#if hasRows}<td class="num right">{formatCount(cost?.rowsAffected) ?? ''}</td>{/if}
						{#if hasBytes}<td class="num right">{formatBytes(cost?.bytes) ?? ''}</td>{/if}
						{#if hasQuery}<td>{#if cost?.queryId}<QueryId id={cost.queryId} />{/if}</td>{/if}
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
</div>

<style>
	.wrap {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 16px;
	}
	.seg button {
		display: inline-flex;
		gap: 6px;
		align-items: center;
		text-transform: capitalize;
	}
	.scroll {
		flex: 1;
		overflow: auto;
	}
	td {
		padding-top: 2px !important;
		padding-bottom: 2px !important;
	}
	td.g,
	th:first-child {
		width: 28px;
		padding-left: 16px;
	}
	.name {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	/* a selected or hovered row is filled with the chip's own colour: outline it to keep it visible */
	tr.sel .chip,
	tr.click:hover .chip {
		background: var(--surface);
		box-shadow: inset 0 0 0 1px var(--border);
		color: var(--text);
	}
	.msg {
		color: var(--muted);
		white-space: pre-wrap;
		font-weight: 400;
		padding: 2px 0 4px;
	}
	.msg[data-kind='error'] {
		color: var(--err);
	}
	.msg[data-kind='warn'] {
		color: var(--warn);
	}
	.right {
		text-align: right;
	}
	.sort {
		border: none;
		background: none;
		padding: 0;
		height: auto;
		font-weight: 600;
		color: var(--muted);
	}
</style>
