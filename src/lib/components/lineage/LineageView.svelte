<script lang="ts">
	// Lineage tab: neighbourhood 2+model+2 (wide levels collapsed), expandable per node, lenses,
	// column lineage highlighting.
	import { untrack } from 'svelte';
	import { SvelteFlow, type Edge, type Node } from '@xyflow/svelte';
	import '@xyflow/svelte/dist/style.css';
	import { api, type ColumnLineage, type Lineage } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import {
		collapseExpansion, columnHighlight, columnRows, edgeKey, EVOLUTION_DASH, filterTypes, FULL, TYPE_ORDER, VIA_DASH, layout, legend, lensCategory, LENSES, mergeLineage, walk,
		pivotTrace, trimNeighbourhood, visibleIds, visibleLineage, NODE_W, type ColumnHighlight, type ColumnTrace, type Direction, type Expansion, type Lens
	} from '#lib/lineage.ts';
	import LineageNode, { type LineageNodeData } from './LineageNode.svelte';
	import MoreNode, { type MoreNodeData } from './MoreNode.svelte';
	import LineageLegend from './LineageLegend.svelte';
	import SummaryCard from './SummaryCard.svelte';
	import FitView from './FitView.svelte';
	import LineageNotice from './LineageNotice.svelte';
	import TypeFilter from './TypeFilter.svelte';
	import ViaEdge from './ViaEdge.svelte';
	import { litByEdge, litByNode } from '#lib/lineageHover.ts';
	import { openNodeMenuAt } from '#lib/contextMenu.svelte.ts';

	let { pid, focusId, column = null, onopen, oncolumn }: {
		pid: number;
		focusId: string;
		column?: string | null;
		onopen: (uniqueId: string) => void;
		oncolumn: (column: string | null) => void;
	} = $props();

	const nodeTypes = { loupe: LineageNode, more: MoreNode };
	const edgeTypes = { via: ViaEdge };
	const MORE = { up: 'more:up', down: 'more:down' } as const;
	/** everything fetched; what of it is in view follows from `base`, `expansions` and `moreIds` */
	let graph = $state.raw<Lineage>({ nodes: [], edges: [] });
	/** the default neighbourhood (and what "+N more" revealed) */
	let base = $state.raw(new Set<string>());
	let expansions = $state.raw<Expansion[]>([]);
	/** ids held behind the "+N more" nodes */
	let moreIds = $state.raw<{ up: string[]; down: string[] }>({ up: [], down: [] });
	let pos = $state.raw(new Map<string, { x: number; y: number; height: number }>());
	let selected = $state(untrack(() => focusId));
	let showCard = $state(false);
	let lens = $state<Lens>('type');
	let colLineage = $state.raw<ColumnLineage | null>(null);
	let fit = $state.raw<{ version: number; nodes: string[] | null }>({ version: 0, nodes: null });
	/** refit once the next layout lands: null fits the default neighbourhood, a list fits those nodes */
	let fitPending: string[] | null | false = null;
	let center = $state.raw<{ x: number; y: number } | null>(null);
	let canvasEl: HTMLDivElement | undefined = $state();

	function setNeighbourhood(l: Lineage, id: string) {
		const t = trimNeighbourhood(l, id);
		const held = new Set([...t.more.up, ...t.more.down]);
		graph = l;
		base = new Set(l.nodes.map((n) => n.uniqueId).filter((n) => !t.hidden.has(n) || held.has(n)));
		expansions = [];
		moreIds = t.more;
		selected = id;
		fitPending = null;
	}

	// Load the neighbourhood (and refresh statuses when data changes).
	$effect(() => {
		void app.version;
		const id = focusId;
		api.getLineage(pid, id, 2, 2).then(
			(l) => {
				if (id !== focusId) return;
				const first = !graph.nodes.some((n) => n.uniqueId === id);
				if (first) return setNeighbourhood(l, id);
				// nodes new to the project since the last fetch join the view
				const known = new Set(graph.nodes.map((n) => n.uniqueId));
				const fresh = l.nodes.map((n) => n.uniqueId).filter((n) => !known.has(n));
				graph = mergeLineage(graph, l);
				if (fresh.length) base = new Set([...base, ...fresh]);
			},
			(e) => app.error(e)
		);
	});

	const baseIds = $derived(new Set([...base, focusId]));
	const held = $derived(new Set([...moreIds.up, ...moreIds.down]));
	const hidden = $derived.by(() => {
		const vis = visibleIds(baseIds, expansions, held);
		return new Set(graph.nodes.map((n) => n.uniqueId).filter((id) => !vis.has(id)));
	});
	/** resource types in view, null for all; left-out types leave dashed "via" edges */
	let only = $state.raw<Set<string> | null>(null);
	const visible = $derived(visibleLineage(graph, hidden));
	const filtered = $derived(filterTypes(visible, only, focusId));
	const view = $derived(filtered.lineage);
	const typeCounts = $derived.by(() => {
		const counts = new Map<string, number>(TYPE_ORDER.map((t) => [t, 0]));
		for (const n of visible.nodes) counts.set(n.resourceType, (counts.get(n.resourceType) ?? 0) + 1);
		return [...counts].map(([type, count]) => ({ type, count }));
	});

	function setOnly(next: Set<string> | null) {
		only = next;
		fitPending = null;
	}
	const more = $derived.by(() => {
		const unheld = visibleIds(baseIds, expansions, new Set());
		const type = new Map(graph.nodes.map((n) => [n.uniqueId, n.resourceType]));
		const counts = (id: string) => unheld.has(id) && (!only || only.has(type.get(id) ?? ''));
		return { up: moreIds.up.filter(counts).length, down: moreIds.down.filter(counts).length };
	});
	/** the view plus the "+N more" stand-ins, as laid out and walked */
	const shown = $derived.by(() => {
		const ids: { uniqueId: string }[] = [...view.nodes];
		const edges = [...view.edges];
		if (more.up) {
			ids.push({ uniqueId: MORE.up });
			edges.push([MORE.up, focusId]);
		}
		if (more.down) {
			ids.push({ uniqueId: MORE.down });
			edges.push([focusId, MORE.down]);
		}
		return { nodes: ids, edges };
	});

	/** stop holding `ids` behind the "+N more" nodes */
	function release(ids: Set<string>) {
		if (![...moreIds.up, ...moreIds.down].some((id) => ids.has(id))) return;
		moreIds = { up: moreIds.up.filter((id) => !ids.has(id)), down: moreIds.down.filter((id) => !ids.has(id)) };
	}

	function showMore(dir: 'up' | 'down') {
		const ids = moreIds[dir].filter((id) => hidden.has(id));
		release(new Set(moreIds[dir]));
		if (selected === MORE[dir]) selected = focusId;
		fitPending = [focusId, ...ids];
	}

	// Status lens while a run is active, back to the user's lens after.
	let lensBeforeRun: Lens | null = null;
	$effect(() => {
		if (app.runActive && lensBeforeRun === null) {
			lensBeforeRun = lens;
			lens = 'status';
		} else if (!app.runActive && lensBeforeRun !== null) {
			lens = lensBeforeRun;
			lensBeforeRun = null;
		}
	});

	/**
	 * The column trace: the page's `?column=` on the focused node, or any node's column clicked in
	 * the graph. Only a trace on the focused node goes into the URL.
	 */
	let trace = $state.raw<ColumnTrace | null>(untrack(() => (column ? { node: focusId, column } : null)));
	$effect(() => {
		const c = column;
		untrack(() => {
			if (c) {
				if (trace?.node !== focusId || trace.column !== c) trace = { node: focusId, column: c };
			} else if (trace?.node === focusId) trace = null;
		});
	});
	/** nodes showing all their columns */
	let colsOpen = $state.raw(new Set<string>());

	$effect(() => {
		const t = trace;
		colLineage = null;
		if (!t) return;
		api.columnLineage(pid, t.node, t.column).then(
			(c) => {
				if (t !== trace) return;
				colLineage = c;
				// fit the traced chain once it lays out
				if (c.available) {
					const inView = new Set(view.nodes.map((n) => n.uniqueId));
					const ids = [...columnHighlight(t.node, t.column, c.edges).columns.keys()].filter((id) => inView.has(id));
					if (ids.length > 1) fitPending = ids;
				}
			},
			(e) => app.error(e)
		);
	});

	const highlight: ColumnHighlight | null = $derived(
		trace && colLineage?.available ? columnHighlight(trace.node, trace.column, colLineage.edges) : null
	);

	/** a click on a column row in any node: re-centre the trace there (again: stop tracing) */
	function pivot(id: string, col: string) {
		const next = pivotTrace(trace, id, col);
		trace = next;
		if (next) selected = next.node;
		if (next?.node === focusId) oncolumn(next.column);
		else if (column) oncolumn(null);
	}

	function toggleCols(id: string) {
		const next = new Set(colsOpen);
		if (!next.delete(id)) next.add(id);
		colsOpen = next;
	}

	/** column rows per node in view */
	const rowsOf = $derived(
		new Map(view.nodes.map((n) => [n.uniqueId, columnRows(n, highlight?.columns.get(n.uniqueId) ?? [], colsOpen.has(n.uniqueId))]))
	);

	// Layout whenever the node set or the column rows change.
	$effect(() => {
		const g = shown;
		const rows = new Map<string, number>();
		for (const [id, cols] of rowsOf) if (cols.length) rows.set(id, cols.length);
		layout(g, rows, filtered.via.size ? 140 : 64).then((p) => {
			if (g !== shown) return;
			pos = p;
			if (fitPending !== false && p.size) {
				// Default view: everything when small, else the focused node and its direct neighbours,
				// so the focused node is always on screen.
				let nodes = fitPending;
				if (nodes === null && g.nodes.length > 40) {
					const near = new Set([focusId]);
					for (const [a, b] of g.edges) {
						if (a === focusId) near.add(b);
						if (b === focusId) near.add(a);
					}
					nodes = [...near];
				}
				fitPending = false;
				fit = { version: fit.version + 1, nodes };
			}
		});
	});

	async function expand(id: string, dir: 'up' | 'down', full: boolean) {
		// with types left out one level often adds nothing visible, so go all the way
		const depth = full || only ? FULL : 1;
		try {
			const l = await api.getLineage(pid, id, dir === 'up' ? depth : 0, dir === 'down' ? depth : 0);
			const added = l.nodes.map((n) => n.uniqueId).filter((n) => n !== id);
			graph = mergeLineage(graph, l);
			expansions = [...expansions.filter((e) => !(e.id === id && e.dir === dir)), { id, dir, added }];
			release(new Set(added));
			fitPending = [id, ...added];
		} catch (e) {
			app.error(e);
		}
	}

	function collapse(id: string, dir: 'up' | 'down') {
		expansions = collapseExpansion(baseIds, expansions, held, id, dir);
		if (hidden.has(selected)) selected = id;
		// keep what is left around the node in view
		const near = new Set([id]);
		for (const [p, c] of view.edges) {
			if (p === id) near.add(c);
			if (c === id) near.add(p);
		}
		fitPending = [...near];
	}

	/**
	 * Everything upstream (to sources) or downstream (to exposures) of the focused node, with only
	 * that type shown. Readable like the default view: a wide fan behind "+N more". Its - stub on
	 * the focused node takes it away again.
	 */
	async function traceTo(dir: 'up' | 'down') {
		const nextOnly = new Set([dir === 'up' ? 'source' : 'exposure']);
		try {
			const l = await api.getLineage(pid, focusId, dir === 'up' ? FULL : 0, dir === 'down' ? FULL : 0);
			const t = trimNeighbourhood(filterTypes(l, nextOnly, focusId).lineage, focusId);
			const heldNow = t.more[dir];
			const added = l.nodes.map((n) => n.uniqueId).filter((n) => n !== focusId && (!t.hidden.has(n) || heldNow.includes(n)));
			graph = mergeLineage(graph, l);
			expansions = [...expansions.filter((e) => !(e.id === focusId && e.dir === dir)), { id: focusId, dir, added }];
			release(new Set(added.filter((n) => !heldNow.includes(n))));
			if (heldNow.length) moreIds = { ...moreIds, [dir]: [...new Set([...moreIds[dir], ...heldNow])] };
			only = nextOnly;
			selected = focusId;
			fitPending = null;
		} catch (e) {
			app.error(e);
		}
	}

	function reset() {
		graph = { nodes: [], edges: [] };
		only = null;
		trace = null;
		colsOpen = new Set();
		oncolumn(null);
		api.getLineage(pid, focusId, 2, 2).then((l) => setNeighbourhood(l, focusId), (e) => app.error(e));
	}

	const liveNodes = $derived(app.showingRun?.nodes ?? {});

	/** under the pointer: a node lights its whole chain, an edge itself and its ends; the rest fades */
	let hover = $state.raw<{ node: string } | { edge: [string, string] } | null>(null);
	const lit = $derived(hover === null ? null : 'node' in hover ? litByNode(hover.node, shown.edges) : litByEdge(...hover.edge));
	const fade = (on: boolean) => (lit && on ? 'faded' : undefined);

	const moreNodes: Node[] = $derived(
		(['up', 'down'] as const)
			.filter((dir) => more[dir] && pos.has(MORE[dir]))
			.map((dir) => {
				const p = pos.get(MORE[dir])!;
				const data: MoreNodeData = { count: more[dir], dir, focused: selected === MORE[dir] };
				return { id: MORE[dir], type: 'more', position: { x: p.x, y: p.y }, data, width: NODE_W, height: p.height, class: fade(!lit?.nodes.has(MORE[dir])) };
			})
	);

	const nodes: Node[] = $derived(
		view.nodes
			.filter((n) => pos.has(n.uniqueId))
			.map((n) => {
				// the "+N more" node already stands for the focused node's hidden neighbours
				if (n.uniqueId === focusId && (more.up || more.down))
					n = { ...n, hasHiddenParents: n.hasHiddenParents && !more.up, hasHiddenChildren: n.hasHiddenChildren && !more.down };
				const p = pos.get(n.uniqueId)!;
				const live = liveNodes[n.uniqueId] ?? null;
				const cat = lensCategory(n, lens, live);
				const data: LineageNodeData = {
					node: n,
					focused: n.uniqueId === selected,
					tone: cat.tone,
					live,
					dim: !!highlight && !highlight.columns.has(n.uniqueId) && !colsOpen.has(n.uniqueId),
					columns: rowsOf.get(n.uniqueId) ?? [],
					traced: highlight?.columns.get(n.uniqueId) ?? [],
					focusColumn: trace?.node === n.uniqueId ? trace.column : null,
					expanded: {
						up: expansions.some((e) => e.id === n.uniqueId && e.dir === 'up'),
						down: expansions.some((e) => e.id === n.uniqueId && e.dir === 'down')
					},
					onexpand: expand,
					oncollapse: collapse,
					...(lens === 'tests' ? { testsGlyph: cat.glyph ?? null, failCount: n.tests.failing } : {}),
					colsExpanded: colsOpen.has(n.uniqueId),
					ontogglecols: toggleCols,
					oncolumn: pivot
				};
				return { id: n.uniqueId, type: 'loupe', position: { x: p.x, y: p.y }, data, width: NODE_W, height: p.height, class: fade(!lit?.nodes.has(n.uniqueId)) } as Node;
			})
			.concat(moreNodes)
	);

	const edges: Edge[] = $derived(
		shown.edges.map(([s, t]) => {
			const ev = highlight?.edges.get(edgeKey(s, t));
			const dimmed = !!highlight && !ev;
			const hops = filtered.via.get(edgeKey(s, t));
			const faded = fade(!lit?.edges.has(edgeKey(s, t)));
			if (hops !== undefined) {
				const style = `stroke: var(--muted); stroke-width: 1.2; stroke-dasharray: ${VIA_DASH};${dimmed ? ' opacity: 0.3;' : ''}`;
				const labelStyle = faded ? 'opacity: 0.15;' : undefined;
				return { id: `${s}->${t}`, type: 'via', source: s, target: t, style, labelStyle, selectable: false, label: `via ${hops} hidden`, class: faded };
			}
			const style = ev
				? `stroke: var(--text); stroke-width: 1.6; stroke-dasharray: ${EVOLUTION_DASH[ev] || 'none'};`
				: `stroke: var(--muted); stroke-width: 1.2;${dimmed ? ' opacity: 0.3;' : ''}`;
			return { id: `${s}->${t}`, source: s, target: t, style, selectable: false, class: faded };
		})
	);

	const categories = $derived(legend(view.nodes, lens, liveNodes));
	const selNode = $derived(view.nodes.find((n) => n.uniqueId === selected) ?? null);
	const focusNode = $derived(graph.nodes.find((n) => n.uniqueId === focusId) ?? null);

	/** open a node, or reveal what a "+N more" node stands for */
	function activate(id: string) {
		if (id === MORE.up) showMore('up');
		else if (id === MORE.down) showMore('down');
		else onopen(id);
	}

	function onkeydown(e: KeyboardEvent) {
		const dirs: Record<string, Direction> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };
		if (dirs[e.key]) {
			const next = walk(selected, dirs[e.key], shown.edges, pos);
			if (next) {
				selected = next;
				const p = pos.get(next)!;
				center = { x: p.x + NODE_W / 2, y: p.y + p.height / 2 };
			}
		} else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
			const n = view.nodes.find((x) => x.uniqueId === selected);
			const el = canvasEl?.querySelector(`.svelte-flow__node[data-id="${CSS.escape(selected)}"]`);
			if (n && el) openNodeMenuAt(el.getBoundingClientRect(), n);
		} else if (e.key === 'Enter') activate(selected);
		else if (e.key === ' ') showCard = !showCard;
		else if (e.key === 'Escape') showCard = false;
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
</script>

<div class="wrap">
	<div class="bar">
		<div class="seg" role="group" aria-label="Lens">
			{#each LENSES.filter((l) => l.id !== 'score' || app.detail?.dbtScore) as l (l.id)}
				<button class:on={lens === l.id} onclick={() => (lens = l.id)}>{l.label}</button>
			{/each}
		</div>
		<TypeFilter types={typeCounts} {only} focusName={focusNode?.name ?? ''} onchange={setOnly} ontrace={traceTo} />
		<label class="col">
			<span class="muted">column</span>
			<select
				value={trace?.node === focusId ? trace.column : ''}
				onchange={(e) => {
					const v = (e.currentTarget as HTMLSelectElement).value || null;
					if (!v) trace = null;
					oncolumn(v);
				}}
				disabled={!focusNode?.columns.length}
			>
				<option value="">none</option>
				{#each focusNode?.columns ?? [] as c (c)}<option value={c}>{c}</option>{/each}
			</select>
		</label>
		<button class="ghost" onclick={reset}>Reset</button>
		{#if trace && trace.node !== focusId}
			<span class="tracing">tracing <span class="mono">{graph.nodes.find((n) => n.uniqueId === trace?.node)?.name ?? trace.node}.{trace.column}</span>
				<button class="ghost" onclick={() => (trace = null)}>Stop</button></span
			>
		{/if}
		<span class="muted hint">Click a column to trace it, Shift-click + to expand fully, - collapses, arrows walk, Space for summary</span>
	</div>
	{#if trace && colLineage && !colLineage.available}
		<LineageNotice lineage={colLineage} {pid} />
	{/if}
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div class="canvas" tabindex="0" {onkeydown} role="application" aria-label="Lineage graph" bind:this={canvasEl}>
		<SvelteFlow
			{nodes}
			{edges}
			{nodeTypes}
			{edgeTypes}
			nodesDraggable={false}
			nodesConnectable={false}
			elementsSelectable={false}
			zoomOnDoubleClick={false}
			minZoom={0.2}
			maxZoom={2}
			proOptions={{ hideAttribution: true }}
			onnodeclick={({ node, event }) => {
				// keep the arrow keys working after a click
				canvasEl?.focus({ preventScroll: true });
				if (node.type === 'more') return activate(node.id);
				selected = node.id;
				if ((event as MouseEvent).detail >= 2) onopen(node.id);
				else showCard = true;
			}}
			onnodepointerenter={({ node }) => (hover = { node: node.id })}
			onnodepointerleave={() => (hover = null)}
			onedgepointerenter={({ edge }) => (hover = { edge: [edge.source, edge.target] })}
			onedgepointerleave={() => (hover = null)}
			onpaneclick={() => {
				showCard = false;
				canvasEl?.focus({ preventScroll: true });
			}}
		>
			<FitView version={fit.version} nodes={fit.nodes} {center} />
		</SvelteFlow>
		{#if only && view.nodes.length <= 1 && !more.up && !more.down && graph.nodes.length}
			<div class="empty-filter">
				Nothing of the shown types is connected to {focusNode?.name ?? 'this node'} here.
				<button class="ghost" onclick={() => setOnly(null)}>Show all types</button>
			</div>
		{/if}
		{#if categories.length}<LineageLegend {categories} evolutions={!!highlight} via={filtered.via.size > 0} />{/if}
		{#if showCard && selNode}
			<SummaryCard
				node={selNode}
				live={liveNodes[selNode.uniqueId] ?? null}
				parents={view.edges.filter(([, c]) => c === selNode.uniqueId).length}
				children={view.edges.filter(([p]) => p === selNode.uniqueId).length}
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
		min-width: 0;
	}
	.col {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.tracing {
		display: flex;
		align-items: center;
		gap: 6px;
		white-space: nowrap;
	}
	.hint {
		font-size: var(--fs-12);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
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
	}
	/* hover fade: one level for everything off the hovered chain, column dimming included */
	.canvas :global(.svelte-flow__node),
	.canvas :global(.svelte-flow__edge) {
		transition: opacity 0.12s;
	}
	.canvas :global(.svelte-flow__node.faded),
	.canvas :global(.svelte-flow__edge.faded) {
		opacity: 0.15;
	}
	.canvas :global(.svelte-flow__node.faded .dim),
	.canvas :global(.svelte-flow__edge.faded path) {
		opacity: 1 !important;
	}
	.canvas :global(.svelte-flow__edge-label) {
		transition: opacity 0.12s;
	}
	.empty-filter {
		position: absolute;
		top: 8px;
		left: 50%;
		transform: translateX(-50%);
		z-index: 5;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 4px 4px 4px 12px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		color: var(--muted);
		font-size: var(--fs-12);
		white-space: nowrap;
	}
	.canvas :global(.svelte-flow__edge-label) {
		font-size: var(--fs-11);
		color: var(--muted);
		background: var(--bg);
		padding: 0 4px;
		border-radius: 3px;
		font-variant-numeric: tabular-nums;
	}
	@media (max-width: 1100px) {
		.hint {
			display: none;
		}
	}
</style>
