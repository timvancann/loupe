<script lang="ts">
	// Dashed edge standing in for left-out nodes. Its "via N hidden" label sits just after the
	// source node, where edges have not converged yet, so many of them stay readable.
	import { BaseEdge, getBezierPath, type EdgeProps } from '@xyflow/svelte';

	let { id, label, labelStyle, style, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition }: EdgeProps = $props();

	const path = $derived(getBezierPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition })[0]);
</script>

<BaseEdge {id} {path} {label} {labelStyle} {style} labelX={sourceX + 54} labelY={sourceY - 9} />
