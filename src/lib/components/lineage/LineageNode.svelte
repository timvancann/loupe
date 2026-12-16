<script lang="ts" module>
	import type { GraphNode } from '#lib/api.ts';
	import { nodeGlyph, type StatusKind } from '#lib/status.ts';

	export interface LineageNodeData extends Record<string, unknown> {
		node: GraphNode;
		focused: boolean;
		tone: string;
		live: string | null;
		dim: boolean;
		/** column rows shown: the traced ones, or all when expanded */
		columns: string[];
		/** the columns of this node in the current trace */
		traced: string[];
		/** the column the trace is centred on, when it is this node's */
		focusColumn: string | null;
		/** sides expanded with a + click: they show a - that collapses what that click added */
		expanded: { up: boolean; down: boolean };
		onexpand: (id: string, dir: 'up' | 'down', full: boolean) => void;
		oncollapse: (id: string, dir: 'up' | 'down') => void;
		/** the tests lens: its glyph, and the failing count when any fail */
		testsGlyph?: StatusKind | null;
		failCount?: number;
		/** all columns shown */
		colsExpanded?: boolean;
		ontogglecols?: (id: string) => void;
		/** a click on a column row: trace from there */
		oncolumn?: (id: string, column: string) => void;
		/** no + and - stubs (the selector page shows a fixed set) */
		fixed?: boolean;
	}
</script>

<script lang="ts">
	// 180x32 lineage node: type glyph, name, status glyph, and + stubs to expand a level
	// (shift-click: fully), - stubs to collapse it again. Focused node is inverted. Column rows show
	// when a column is traced or the node's columns are expanded; a click on one traces from it.
	import { Handle, Position } from '@xyflow/svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import ChangeBadge from '#lib/components/ChangeBadge.svelte';

	let { data }: { data: LineageNodeData } = $props();
	const n = $derived(data.node);
	const badge = $derived(changes.badge(app.projectId, n.uniqueId));
	const traced = $derived(new Set(data.traced.map((c) => c.toLowerCase())));

	function expand(e: MouseEvent, dir: 'up' | 'down') {
		e.stopPropagation();
		data.onexpand(n.uniqueId, dir, e.shiftKey);
	}
	function collapse(e: MouseEvent, dir: 'up' | 'down') {
		e.stopPropagation();
		data.oncollapse(n.uniqueId, dir);
	}
	function column(e: MouseEvent, c: string) {
		e.stopPropagation();
		data.oncolumn?.(n.uniqueId, c);
	}
	function toggleCols(e: MouseEvent) {
		e.stopPropagation();
		data.ontogglecols?.(n.uniqueId);
	}
	const word = { up: 'parents', down: 'children' } as const;
</script>

{#snippet stub(dir: 'up' | 'down')}
	{@const side = dir === 'up' ? 'left' : 'right'}
	{#if data.fixed}
		<!-- no stubs -->
	{:else if data.expanded[dir]}
		<button class="stub {side} nodrag" onclick={(e) => collapse(e, dir)} title="Hide the {word[dir]} this expanded" aria-label="Collapse {word[dir]} of {n.name}">
			<svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><path d="M1 4h6" /></svg>
		</button>
	{:else if dir === 'up' ? n.hasHiddenParents : n.hasHiddenChildren}
		<button class="stub {side} nodrag" onclick={(e) => expand(e, dir)} title="Show {word[dir]} (shift: all {dir}stream)" aria-label="Expand {word[dir]} of {n.name}">
			<svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><path d="M1 4h6M4 1v6" /></svg>
		</button>
	{/if}
{/snippet}

<div class="node" class:focused={data.focused} class:dim={data.dim} style:--tone="var(--{data.tone})" title={n.uniqueId} use:nodeMenu={n}>
	<Handle type="target" position={Position.Left} isConnectable={false} />
	<div class="head">
		<TypeGlyph type={n.resourceType} live={data.live} colored />
		<span class="name">{n.name}</span>
		{#if badge}<ChangeBadge change={badge.change} base={badge.base} />{/if}
		{#if data.testsGlyph !== undefined}
			{#if data.failCount}<span class="fails num" title="{data.failCount} failing {data.failCount === 1 ? 'test' : 'tests'}">{data.failCount}</span>{/if}
			{#if data.testsGlyph}<StatusGlyph status={data.testsGlyph} />{/if}
		{:else if !data.live && n.status}<StatusGlyph status={nodeGlyph(n.status, n.resourceType)} />{/if}
		{#if n.columns.length && data.ontogglecols}
			<button
				class="colbtn nodrag"
				class:on={data.colsExpanded}
				onclick={toggleCols}
				aria-pressed={!!data.colsExpanded}
				title={data.colsExpanded ? 'Hide columns' : `Show all ${n.columns.length} columns`}
				aria-label="{data.colsExpanded ? 'Hide' : 'Show'} columns of {n.name}"
			>
				<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1.5 2.5h7M1.5 5h7M1.5 7.5h7" /></svg>
			</button>
		{/if}
	</div>
	{#if data.columns.length}
		<div class="cols">
			{#each data.columns as c (c)}
				<button
					class="col mono nodrag"
					class:on={traced.has(c.toLowerCase())}
					class:main={c === data.focusColumn}
					onclick={(e) => column(e, c)}
					title={c === data.focusColumn ? `Stop tracing ${c}` : `Trace ${c} from ${n.name}`}>{c}</button
				>
			{/each}
		</div>
	{/if}
	{@render stub('up')}
	{@render stub('down')}
	<Handle type="source" position={Position.Right} isConnectable={false} />
</div>

<style>
	.node {
		position: relative;
		width: 180px;
		border: 1.5px solid var(--tone);
		background: color-mix(in srgb, var(--tone) var(--tint), var(--surface));
		border-radius: var(--radius);
		color: var(--text);
		font-size: var(--fs-12);
		transition: opacity 0.15s;
	}
	.node.focused {
		background: var(--text);
		border-color: var(--text);
		color: var(--bg);
		font-weight: 600;
	}
	.node.focused :global(.t) {
		stroke: var(--bg);
	}
	.node.dim {
		opacity: 0.3;
	}
	.head {
		height: 29px;
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 0 8px;
	}
	.name {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fails {
		flex: none;
		color: var(--err);
		font-weight: 600;
	}
	.node.focused .fails {
		color: inherit;
	}
	.colbtn {
		flex: none;
		width: 16px;
		height: 16px;
		padding: 0;
		display: grid;
		place-items: center;
		border: none;
		border-radius: 3px;
		background: transparent;
		color: inherit;
		opacity: 0.55;
	}
	.colbtn:hover,
	.colbtn.on {
		opacity: 1;
		background: color-mix(in srgb, currentColor 14%, transparent);
	}
	.colbtn svg {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.3;
		stroke-linecap: round;
	}
	.cols {
		padding: 0 4px 4px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.col {
		height: 18px;
		line-height: 18px;
		padding: 0 6px;
		border: none;
		border-radius: 3px;
		background: var(--surface);
		color: var(--muted);
		font-weight: 400;
		font-size: inherit;
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.col.on {
		background: color-mix(in srgb, var(--tone) 30%, var(--surface));
		color: var(--text);
	}
	.col:hover {
		outline: 1px solid var(--muted);
	}
	.col.main {
		font-weight: 600;
		outline: 1px solid var(--text);
	}
	/* the focus node is inverted: its rows follow it rather than the page */
	.node.focused .col {
		background: color-mix(in srgb, var(--bg) 16%, transparent);
		color: var(--bg);
	}
	.node.focused .col.on {
		background: var(--bg);
		color: var(--text);
	}
	.node.focused .col:hover,
	.node.focused .col.main {
		outline-color: var(--bg);
	}
	/* centred on the 29px head row (inside the 1.5px border), so on the 32px node */
	.stub {
		position: absolute;
		top: 6.5px;
		width: 16px;
		height: 16px;
		padding: 0;
		border-radius: 50%;
		display: grid;
		place-items: center;
		color: var(--text);
		background: var(--surface);
		border: 1px solid var(--muted);
		z-index: 2;
	}
	.stub:hover:not(:disabled) {
		background: var(--raised);
		border-color: var(--text);
	}
	.stub svg {
		display: block;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.5;
		stroke-linecap: round;
	}
	.stub.left {
		left: -9px;
	}
	.stub.right {
		right: -9px;
	}
	.node :global(.svelte-flow__handle) {
		opacity: 0;
		pointer-events: none;
		min-width: 1px;
		min-height: 1px;
		width: 1px;
		height: 1px;
		top: 14.5px;
	}
</style>
