<script lang="ts">
	// Resource type glyphs: line drawings, distinct from the filled status glyphs. They are muted,
	// since the shape already tells the types apart; only the lineage graph and its legend pass
	// `colored`, where the type colour helps read the graph. When `live` is set (the node is in the
	// active run) the status glyph takes its place.
	import { typeTone } from '#lib/status.ts';
	import StatusGlyph from './StatusGlyph.svelte';

	let { type, live = null, size = 14, colored = false }: { type: string; live?: string | null; size?: number; colored?: boolean } = $props();
</script>

{#if live}
	<StatusGlyph status={live} {size} />
{:else}
	<svg class="t" width={size} height={size} viewBox="0 0 12 12" role="img" aria-label={type} style:--tone={colored ? `var(--${typeTone(type)})` : 'var(--muted)'}>
		<title>{type}</title>
		{#if type === 'model'}
			<!-- a cube: a plain square read as a checkbox -->
			<path d="M6 1.2l4.3 2.4v4.8L6 10.8 1.7 8.4V3.6zM1.7 3.6L6 6l4.3-2.4M6 6v4.8" />
		{:else if type === 'source'}
			<ellipse cx="6" cy="3" rx="4.2" ry="1.6" />
			<path d="M1.8 3v6c0 .9 1.9 1.6 4.2 1.6s4.2-.7 4.2-1.6V3" />
		{:else if type === 'seed'}
			<rect x="1.5" y="1.5" width="9" height="9" rx="1" />
			<path d="M1.5 5h9M5 5v5.5" />
		{:else if type === 'snapshot'}
			<rect x="1.5" y="1.5" width="9" height="9" rx="1.5" />
			<path d="M6 3.8V6l1.6 1.2" />
		{:else if type === 'exposure'}
			<path d="M6 1.2L10.8 6 6 10.8 1.2 6z" />
		{:else if type === 'test' || type === 'unit_test'}
			<!-- a flask: a check mark read as "passed" next to a failing status -->
			<path d="M4.3 1.3h3.4M5 1.3v3.2L2.1 9.5c-.4.7.1 1.3.8 1.3h6.2c.7 0 1.2-.6.8-1.3L7 4.5V1.3M3.4 7.3h5.2" />
		{:else if type === 'macro'}
			<path d="M4.2 1.5C3 1.5 3 2.3 3 3.2v1.4C3 5.4 2.4 6 1.6 6c.8 0 1.4.6 1.4 1.4v1.4c0 .9 0 1.7 1.2 1.7M7.8 1.5c1.2 0 1.2.8 1.2 1.7v1.4c0 .8.6 1.4 1.4 1.4-.8 0-1.4.6-1.4 1.4v1.4c0 .9 0 1.7-1.2 1.7" />
		{:else}
			<circle cx="6" cy="6" r="1.8" />
		{/if}
	</svg>
{/if}

<style>
	.t {
		flex: none;
		fill: none;
		stroke: var(--tone, var(--muted));
		stroke-width: 1.3;
		stroke-linejoin: round;
		stroke-linecap: round;
		vertical-align: -1px;
	}
</style>
