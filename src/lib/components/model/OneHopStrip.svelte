<script lang="ts">
	// One hop of lineage at the top of the overview: parents, the node, children. Four per side,
	// then "+N more", which shows the rest in place. The full graph is one link away.
	import type { NodeDetail, NodeRef } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import { nodeGlyph } from '#lib/status.ts';

	const SHOWN = 4;
	let { node, pid }: { node: NodeDetail; pid: number } = $props();
	let all = $state({ parents: false, children: false });
</script>

{#snippet side(list: NodeRef[], which: 'parents' | 'children')}
	{@const shown = all[which] ? list : list.slice(0, SHOWN)}
	<ul class="side {which}" aria-label={which === 'parents' ? 'Parents' : 'Children'}>
		{#each shown as r (r.uniqueId)}
			<li>
				<a class="item" href={nodeHref(pid, r.uniqueId)} use:nodeMenu={r} title={r.name}>
					<TypeGlyph type={r.resourceType} live={app.liveStatus(r.uniqueId)} />
					<span class="ellipsis">{r.name}</span>
					{#if r.status && !app.liveStatus(r.uniqueId)}<StatusGlyph status={nodeGlyph(r.status, r.resourceType)} />{/if}
				</a>
			</li>
		{:else}
			<li class="muted none">{which === 'parents' ? 'No parents' : 'No children'}</li>
		{/each}
		{#if list.length > SHOWN}
			<li>
				<button class="ghost more" aria-expanded={all[which]} onclick={() => (all[which] = !all[which])}>
					{all[which] ? 'Show fewer' : `+${list.length - SHOWN} more`}
				</button>
			</li>
		{/if}
	</ul>
{/snippet}

<div class="strip" aria-label="One hop of lineage">
	{@render side(node.parents, 'parents')}
	<svg class="arrow" width="24" height="10" viewBox="0 0 24 10" aria-hidden="true"><path d="M1 5h20M17 1l4 4-4 4" /></svg>
	<div class="self">
		<TypeGlyph type={node.resourceType} />
		<span class="ellipsis">{node.name}</span>
		<a class="lineage" href={nodeHref(pid, node.uniqueId, 'lineage')}>Lineage</a>
	</div>
	<svg class="arrow" width="24" height="10" viewBox="0 0 24 10" aria-hidden="true"><path d="M1 5h20M17 1l4 4-4 4" /></svg>
	{@render side(node.children, 'children')}
</div>

<style>
	.strip {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto minmax(0, max-content) auto minmax(0, 1fr);
		align-items: center;
		gap: 12px;
		padding: 12px 16px;
		border-bottom: 1px solid var(--border-subtle, var(--border));
	}
	.side {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}
	.side.parents {
		align-items: flex-end;
	}
	.side.children {
		align-items: flex-start;
	}
	.side li {
		max-width: 100%;
		min-width: 0;
	}
	.item {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 24px;
		padding: 0 8px;
		border-radius: var(--radius);
		background: var(--raised);
		color: var(--text);
		min-width: 0;
		max-width: 260px;
	}
	.item:hover {
		text-decoration: none;
		background: var(--border-subtle, var(--border));
	}
	.none {
		font-size: var(--fs-12);
		padding: 0 8px;
	}
	.more {
		height: 22px;
		padding: 0 8px;
		color: var(--muted);
		font-size: var(--fs-12);
	}
	.self {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 30px;
		padding: 0 12px;
		border-radius: var(--radius);
		background: var(--text);
		color: var(--bg);
		font-weight: 600;
		min-width: 0;
	}
	.self :global(.t) {
		stroke: var(--bg);
	}
	.lineage {
		color: var(--bg);
		font-weight: 400;
		font-size: var(--fs-12);
		opacity: 0.75;
		text-decoration: underline;
	}
	.arrow {
		flex: none;
		fill: none;
		stroke: var(--muted);
		stroke-width: 1.4;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
