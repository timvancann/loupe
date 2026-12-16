<script lang="ts">
	import type { GraphNode } from '#lib/api.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';

	let { node, live, parents, children, onopen, onclose }: {
		node: GraphNode;
		live: string | null;
		parents: number;
		children: number;
		onopen: () => void;
		onclose: () => void;
	} = $props();
	const status = $derived(live ?? node.status);
</script>

<div class="card" role="dialog" aria-label="Summary of {node.name}">
	<div class="h">
		<TypeGlyph type={node.resourceType} />
		<strong class="ellipsis">{node.name}</strong>
		<button class="ghost x" onclick={onclose} aria-label="Close summary">Close</button>
	</div>
	<dl>
		<dt>type</dt><dd>{node.resourceType}{node.materialized ? `, ${node.materialized}` : ''}</dd>
		<dt>layer</dt><dd>{node.layer}</dd>
		<dt>status</dt><dd>{#if status}<StatusGlyph {status} /> {status}{:else}<span class="muted">not run</span>{/if}</dd>
		<dt>tests</dt>
		<dd class="num">
			{#if !node.tests.total}<span class="muted">none</span>
			{:else if node.tests.failing}<StatusGlyph status="fail" /> {node.tests.failing} of {node.tests.total} failing
			{:else if !node.tests.run}<StatusGlyph status="never" /> {node.tests.total} not run
			{:else}<StatusGlyph status="pass" /> {node.tests.run} of {node.tests.total} pass{/if}
		</dd>
		<dt>columns</dt><dd class="num">{node.columns.length}</dd>
		<dt>shown</dt><dd class="num">{parents} parents, {children} children{node.hasHiddenParents || node.hasHiddenChildren ? ', more hidden' : ''}</dd>
	</dl>
	<button class="primary" onclick={onopen}>Open <kbd>Enter</kbd></button>
</div>

<style>
	.card {
		position: absolute;
		right: 8px;
		bottom: 8px;
		width: 260px;
		z-index: 5;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		padding: 8px 12px 12px;
	}
	.h {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.x {
		margin-left: auto;
		color: var(--muted);
		padding: 0 4px;
	}
	dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 2px 12px;
		margin: 8px 0 10px;
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.primary kbd {
		margin-left: 6px;
		color: inherit;
		background: transparent;
		border-color: currentColor;
		opacity: 0.7;
	}
</style>
