<script lang="ts">
	// Inside <SvelteFlow>: refits the viewport whenever `version` changes (to `nodes` when given,
	// else everything), and pans to `center`.
	import { useSvelteFlow } from '@xyflow/svelte';

	let { version, nodes = null, center, minZoom = 0.4 }: {
		version: number;
		nodes?: string[] | null;
		/** pans here; with `zoom`, also zooms in to at least that */
		center: { x: number; y: number; zoom?: number } | null;
		/** lowest zoom a fit may use; the types-only view goes further out */
		minZoom?: number;
	} = $props();
	const flow = useSvelteFlow();

	$effect(() => {
		if (!version) return;
		const only = nodes?.map((id) => ({ id }));
		// outside the effect (fitView reads and writes flow state); it waits for the nodes to be measured
		const t = setTimeout(() => flow.fitView({ padding: '32px', minZoom, maxZoom: 1.1, duration: 150, nodes: only }), 50);
		return () => clearTimeout(t);
	});

	$effect(() => {
		if (center) flow.setCenter(center.x, center.y, { zoom: Math.max(flow.getZoom(), center.zoom ?? 0), duration: 150 });
	});
</script>
