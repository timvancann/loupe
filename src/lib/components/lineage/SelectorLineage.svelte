<script lang="ts">
	// The graph of a resolved selector (ruling 16): every selected node, no focus node, lenses and
	// a legend as on a model's Lineage tab. Cmd-F searches node names in the canvas; Enter steps
	// through the matches. Above MAX_NAMED nodes it draws types only, as small squares. A small
	// selection opens no smaller than 0.75, so its names stay readable (pan for the rest).
	import { SvelteFlow, type Edge, type Node } from '@xyflow/svelte';
	import '@xyflow/svelte/dist/style.css';
	import { tick, untrack } from 'svelte';
	import type { Lineage } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { layout, legend, lensCategory, LENSES, MAX_NAMED, NODE_W, searchNodes, type Lens } from '#lib/lineage.ts';
	import LineageNode, { type LineageNodeData } from './LineageNode.svelte';
	import TypeDot, { DOT, type TypeDotData } from './TypeDot.svelte';
	import LineageLegend from './LineageLegend.svelte';
	import SummaryCard from './SummaryCard.svelte';
	import FitView from './FitView.svelte';

	let { lineage, onopen }: { lineage: Lineage; onopen: (uniqueId: string) => void } = $props();

	const nodeTypes = { loupe: LineageNode, dot: TypeDot };
	const compact = $derived(lineage.nodes.length > MAX_NAMED);
	let lens = $state<Lens>('type');
	let pos = $state.raw(new Map<string, { x: number; y: number; height: number }>());
	let fit = $state.raw<{ version: number; nodes: string[] | null }>({ version: 0, nodes: null });
	let center = $state.raw<{ x: number; y: number; zoom?: number } | null>(null);
	let selected = $state<string | null>(null);
	let showCard = $state(false);
	let canvasEl: HTMLDivElement | undefined = $state();

	$effect(() => {
		const l = lineage;
		const small = compact;
		layout(l, new Map(), small ? 40 : 64, small ? { w: DOT, h: DOT, gap: 6 } : null).then((p) => {
			if (l !== lineage) return;
			pos = p;
			fit = { version: fit.version + 1, nodes: null };
		});
	});

	// ---- Cmd-F search ----
	let searching = $state(false);
	let query = $state('');
	let hit = $state(0);
	let searchEl: HTMLInputElement | undefined = $state();
	const matches = $derived(searchNodes(lineage.nodes, query));
	const matchSet = $derived(new Set(matches));

	async function openSearch() {
		searching = true;
		await tick();
		searchEl?.focus();
		searchEl?.select();
	}
	function closeSearch() {
		searching = false;
		query = '';
		canvasEl?.focus({ preventScroll: true });
	}
	/** select the next (or previous) match and centre it, zoomed in far enough to read */
	function step(dir: 1 | -1) {
		if (!matches.length) return;
		hit = (hit + dir + matches.length) % matches.length;
		const id = matches[hit];
		selected = id;
		const p = pos.get(id);
		if (p) center = { x: p.x + (compact ? DOT : NODE_W) / 2, y: p.y + p.height / 2, zoom: compact ? 1.5 : 0.9 };
	}
	// typing jumps to the first match, as a browser's find does
	$effect(() => {
		void query;
		untrack(() => {
			hit = -1;
			if (matches.length) step(1);
		});
	});

	const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
	function onwindowkey(e: KeyboardEvent) {
		const mod = isMac ? e.metaKey : e.ctrlKey;
		if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f') {
			e.preventDefault();
			openSearch();
		}
	}
	function onsearchkey(e: KeyboardEvent) {
		if (e.key === 'Enter') step(e.shiftKey ? -1 : 1);
		else if (e.key === 'Escape') closeSearch();
		else return;
		e.preventDefault();
		e.stopPropagation();
	}

	const liveNodes = $derived(app.showingRun?.nodes ?? {});
	const faded = (id: string) => (query.trim() && !matchSet.has(id) ? 'faded' : undefined);

	const nodes: Node[] = $derived(
		lineage.nodes
			.filter((n) => pos.has(n.uniqueId))
			.map((n) => {
				const p = pos.get(n.uniqueId)!;
				const live = liveNodes[n.uniqueId] ?? null;
				const cat = lensCategory(n, lens, live);
				if (compact) {
					const data: TypeDotData = { node: n, tone: cat.tone, glyph: cat.glyph, label: cat.label, focused: n.uniqueId === selected };
					// the selected square names itself and sits above its neighbours
					if (n.uniqueId === selected)
						return { id: n.uniqueId, type: 'dot', position: { x: p.x, y: p.y }, data, width: DOT, height: DOT, zIndex: 5 } as Node;
					return { id: n.uniqueId, type: 'dot', position: { x: p.x, y: p.y }, data, width: DOT, height: DOT, class: faded(n.uniqueId) } as Node;
				}
				const data: LineageNodeData = {
					node: n,
					focused: n.uniqueId === selected,
					tone: cat.tone,
					live,
					dim: false,
					columns: [],
					traced: [],
					focusColumn: null,
					expanded: { up: false, down: false },
					onexpand: () => {},
					oncollapse: () => {},
					fixed: true,
					...(lens === 'tests' ? { testsGlyph: cat.glyph ?? null, failCount: n.tests.failing } : {})
				};
				return { id: n.uniqueId, type: 'loupe', position: { x: p.x, y: p.y }, data, width: NODE_W, height: p.height, class: faded(n.uniqueId) } as Node;
			})
	);

	const edges: Edge[] = $derived(
		lineage.edges.map(([s, t]) => ({
			id: `${s}->${t}`,
			source: s,
			target: t,
			selectable: false,
			style: `stroke: var(--muted); stroke-width: ${compact ? 0.8 : 1.2};`,
			class: query.trim() && !(matchSet.has(s) || matchSet.has(t)) ? 'faded' : undefined
		}))
	);

	const categories = $derived(legend(lineage.nodes, lens, liveNodes));
	const selNode = $derived(lineage.nodes.find((n) => n.uniqueId === selected) ?? null);
</script>

<svelte:window onkeydown={onwindowkey} />

<div class="wrap">
	<div class="bar">
		<div class="seg" role="group" aria-label="Lens">
			{#each LENSES.filter((l) => l.id !== 'score' || app.detail?.dbtScore) as l (l.id)}
				<button class:on={lens === l.id} onclick={() => (lens = l.id)}>{l.label}</button>
			{/each}
		</div>
		<span class="muted num">{lineage.nodes.length} {lineage.nodes.length === 1 ? 'node' : 'nodes'}, {lineage.edges.length} {lineage.edges.length === 1 ? 'edge' : 'edges'}</span>
		<button class="ghost" onclick={openSearch} title="Search names in the graph">Find <kbd>{isMac ? 'Cmd' : 'Ctrl'} F</kbd></button>
	</div>
	{#if compact}
		<div class="notice">
			<span class="reason">{lineage.nodes.length} nodes is more than {MAX_NAMED}, so the graph shows types only. Hover a square for its name, or narrow the selector.</span>
		</div>
	{/if}
	<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
	<div class="canvas" tabindex="0" role="application" aria-label="Lineage graph of the selection" bind:this={canvasEl}>
		<SvelteFlow
			{nodes}
			{edges}
			{nodeTypes}
			nodesDraggable={false}
			nodesConnectable={false}
			elementsSelectable={false}
			zoomOnDoubleClick={false}
			minZoom={0.05}
			maxZoom={2}
			onlyRenderVisibleElements={compact}
			proOptions={{ hideAttribution: true }}
			onnodeclick={({ node, event }) => {
				canvasEl?.focus({ preventScroll: true });
				selected = node.id;
				if ((event as MouseEvent).detail >= 2) onopen(node.id);
				else showCard = true;
			}}
			onpaneclick={() => (showCard = false)}
		>
			<FitView version={fit.version} nodes={fit.nodes} {center} minZoom={compact ? 0.05 : lineage.nodes.length <= 30 ? 0.75 : 0.4} />
		</SvelteFlow>
		{#if searching}
			<div class="search" role="search">
				<input
					bind:this={searchEl}
					bind:value={query}
					onkeydown={onsearchkey}
					placeholder="Find a node by name"
					aria-label="Find a node by name"
					spellcheck="false"
				/>
				<span class="muted num count">{query.trim() ? (matches.length ? `${hit + 1} of ${matches.length}` : 'no match') : ''}</span>
				<button class="ghost" onclick={() => step(1)} disabled={!matches.length} title="Next match (Enter)">Next</button>
				<button class="ghost" onclick={closeSearch} title="Close (Esc)">Close</button>
			</div>
		{/if}
		{#if categories.length}<LineageLegend {categories} evolutions={false} />{/if}
		{#if showCard && selNode}
			<SummaryCard
				node={selNode}
				live={liveNodes[selNode.uniqueId] ?? null}
				parents={lineage.edges.filter(([, c]) => c === selNode.uniqueId).length}
				children={lineage.edges.filter(([p]) => p === selNode.uniqueId).length}
				onopen={() => onopen(selNode.uniqueId)}
				onclose={() => (showCard = false)}
			/>
		{/if}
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
		border-bottom: 1px solid var(--border);
	}
	.notice {
		padding: 4px 16px;
		border-bottom: 1px solid var(--border);
	}
	.canvas {
		position: relative;
		flex: 1;
		min-height: 0;
		outline: none;
	}
	.canvas :global(.svelte-flow) {
		--xy-background-color: var(--bg);
		--xy-edge-stroke: var(--muted);
		--xy-attribution-background-color: transparent;
		background: var(--bg);
	}
	.canvas :global(.svelte-flow__attribution a) {
		color: var(--muted);
	}
	.canvas :global(.svelte-flow__node) {
		cursor: pointer;
		transition: opacity 0.12s;
	}
	.canvas :global(.svelte-flow__edge) {
		transition: opacity 0.12s;
	}
	.canvas :global(.svelte-flow__node.faded),
	.canvas :global(.svelte-flow__edge.faded) {
		opacity: 0.15;
	}
	.search {
		position: absolute;
		top: 8px;
		left: 8px;
		z-index: 6;
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
	}
	.search input {
		width: 220px;
	}
	.count {
		min-width: 56px;
		font-size: var(--fs-12);
	}
</style>
