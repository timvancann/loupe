<script lang="ts">
	import type { Category } from '#lib/lineage.ts';
	import { EVOLUTION_DASH, EVOLUTION_LABEL, VIA_DASH, type Evolution } from '#lib/lineage.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { categories, evolutions, via = false }: { categories: Category[]; evolutions: boolean; via?: boolean } = $props();
	const EV: Evolution[] = ['passthrough', 'rename', 'transformation'];
</script>

<div class="legend">
	{#each categories as c (c.key)}
		<div class="row">
			<span class="sw" style:--tone="var(--{c.tone})"></span>
			{#if c.glyph}<StatusGlyph status={c.glyph} size={10} />{/if}
			{c.label}
		</div>
	{/each}
	{#if via}
		<div class="sep"></div>
		<div class="row">
			<svg width="22" height="8"><line x1="1" y1="4" x2="21" y2="4" stroke="var(--muted)" stroke-width="1.2" stroke-dasharray={VIA_DASH} /></svg>
			via hidden types
		</div>
	{/if}
	{#if evolutions}
		<div class="sep"></div>
		{#each EV as e (e)}
			<div class="row">
				<svg width="22" height="8"><line x1="1" y1="4" x2="21" y2="4" stroke="var(--text)" stroke-width="1.6" stroke-dasharray={EVOLUTION_DASH[e]} /></svg>
				{EVOLUTION_LABEL[e]}
			</div>
		{/each}
	{/if}
</div>

<style>
	.legend {
		position: absolute;
		top: 8px;
		right: 8px;
		z-index: 5;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		padding: 6px 10px;
		font-size: var(--fs-12);
		display: flex;
		flex-direction: column;
		gap: 3px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.sw {
		width: 10px;
		height: 10px;
		border-radius: 2px;
		background: var(--tone);
	}
	.sep {
		border-top: 1px solid var(--border);
		margin: 3px 0;
	}
</style>
