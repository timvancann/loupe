<script lang="ts" module>
	export interface MoreNodeData extends Record<string, unknown> {
		count: number;
		dir: 'up' | 'down';
		focused: boolean;
	}
</script>

<script lang="ts">
	// Stand-in for the direct parents or children left out of a wide neighbourhood. Click shows them.
	import { Handle, Position } from '@xyflow/svelte';

	let { data }: { data: MoreNodeData } = $props();
</script>

<div class="more" class:focused={data.focused} title="Show all {data.dir === 'up' ? 'parents' : 'children'}">
	<Handle type="target" position={Position.Left} isConnectable={false} />
	+{data.count} more {data.dir === 'up' ? 'parents' : 'children'}
	<Handle type="source" position={Position.Right} isConnectable={false} />
</div>

<style>
	.more {
		width: 180px;
		height: 32px;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 1px dashed var(--muted);
		border-radius: var(--radius);
		background: var(--surface);
		color: var(--muted);
		font-size: var(--fs-12);
		font-variant-numeric: tabular-nums;
	}
	.more:hover,
	.more.focused {
		color: var(--text);
		border-color: var(--text);
	}
	.more.focused {
		font-weight: 600;
	}
	.more :global(.svelte-flow__handle) {
		opacity: 0;
		pointer-events: none;
		min-width: 1px;
		min-height: 1px;
		width: 1px;
		height: 1px;
	}
</style>
