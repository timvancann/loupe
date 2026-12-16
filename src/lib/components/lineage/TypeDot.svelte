<script lang="ts" module>
	import type { GraphNode } from '#lib/api.ts';
	import type { StatusKind } from '#lib/status.ts';

	export interface TypeDotData extends Record<string, unknown> {
		node: GraphNode;
		tone: string;
		/** status-like lenses: the shape that carries the state, so it is never colour alone */
		glyph?: StatusKind;
		label: string;
		focused: boolean;
	}
	export const DOT = 14;
</script>

<script lang="ts">
	// The types-only node of a big selector graph: a square in the lens colour with the lens
	// glyph inside, its name on hover.
	import { Handle, Position } from '@xyflow/svelte';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import StatusGlyph from '../common/StatusGlyph.svelte';

	let { data }: { data: TypeDotData } = $props();
</script>

<div class="dot" class:focused={data.focused} class:glyphed={!!data.glyph} style:--tone="var(--{data.tone})" title="{data.node.name} ({data.node.resourceType}), {data.label}" use:nodeMenu={data.node}>
	{#if data.glyph}<StatusGlyph status={data.glyph} size={10} />{/if}
	{#if data.focused}<span class="label">{data.node.name}</span>{/if}
	<Handle type="target" position={Position.Left} isConnectable={false} />
	<Handle type="source" position={Position.Right} isConnectable={false} />
</div>

<style>
	.dot {
		width: 14px;
		height: 14px;
		border-radius: 3px;
		border: 1.5px solid var(--tone);
		background: color-mix(in srgb, var(--tone) 45%, var(--surface));
		display: grid;
		place-items: center;
		position: relative;
	}
	.dot.glyphed {
		background: var(--surface);
	}
	/* the selected square (a find match): an accent ring and its name, never a status colour */
	.dot.focused {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.label {
		position: absolute;
		left: calc(100% + 8px);
		top: 50%;
		transform: translateY(-50%);
		padding: 1px 6px;
		border: 1px solid var(--accent);
		border-radius: 3px;
		background: var(--surface);
		color: var(--text);
		font-size: var(--fs-12);
		font-weight: 600;
		white-space: nowrap;
		pointer-events: none;
	}
	.dot :global(.svelte-flow__handle) {
		opacity: 0;
		pointer-events: none;
		min-width: 1px;
		min-height: 1px;
		width: 1px;
		height: 1px;
	}
</style>
