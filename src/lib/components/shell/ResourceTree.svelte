<script lang="ts" module>
	import { SvelteSet } from 'svelte/reactivity';
	import { TYPE_ORDER } from '#lib/status.ts';
	// Expansion state per project, kept for the session.
	const expansion = new Map<number, SvelteSet<string>>();
	function openSet(pid: number): SvelteSet<string> {
		let s = expansion.get(pid);
		if (!s) expansion.set(pid, (s = new SvelteSet<string>([...TYPE_ORDER.slice(0, 2), 'macro:Project'])));
		return s;
	}
	// Resources or macros, kept for the session.
	let sidebarView = $state<'resources' | 'macros'>('resources');
	// "Only problems", kept for the session.
	let onlyProblems = $state(false);
</script>

<script lang="ts">
	// Sidebar: resources by type, then nested folders, with a filter box. Selection is a raised
	// fill + 600. Folders start collapsed; a filter expands every branch holding a match. Folders
	// and type groups show the worst status below them, so a collapsed folder can't hide an error.
	// A folder crumb scopes the tree to that folder until "Show all" or a page outside it.
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { app } from '#lib/stores/app.svelte.ts';
	import { inReveal } from '#lib/stores/crumbs.ts';
	import { macroHref, nodeHref } from '#lib/paths.ts';
	import { nodeGlyph, typePlural } from '#lib/status.ts';
	import { allKeys, ancestorKeys, buildMacroTree, buildTree, findFolder, MACRO_GROUPS, macroItem, problemOf, type FolderNode } from '#lib/tree.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import ChangeBadge from '#lib/components/ChangeBadge.svelte';

	let filter = $state('');
	const open = $derived(openSet(app.projectId ?? 0));
	const current = $derived(page.params.uid ?? null);
	const macros = $derived(sidebarView === 'macros');
	const problemsOnly = $derived(onlyProblems && !macros);
	const groups = $derived(macros ? buildMacroTree(app.tree, filter) : buildTree(app.tree, filter, undefined, problemsOnly));
	const scope = $derived(app.treeScope?.view === sidebarView ? app.treeScope : null);
	const scoped = $derived(scope?.key ? findFolder(groups, scope.key) : null);
	const currentItem = $derived(current ? app.tree.find((t) => t.uniqueId === current) : null);
	const keysOf = (it: (typeof app.tree)[number]) => ancestorKeys(it.resourceType === 'macro' ? macroItem(it) : it);

	// Reveal the node or macro being viewed, switching to its view.
	$effect(() => {
		const it = currentItem;
		if (!it) return;
		const isMacro = it.resourceType === 'macro';
		sidebarView = isMacro ? 'macros' : 'resources';
		for (const k of keysOf(it)) open.add(k);
	});

	// A folder crumb: switch to its view and open the folder and everything above it.
	$effect(() => {
		const r = app.treeScope;
		if (!r) return;
		untrack(() => {
			sidebarView = r.view;
			let k = '';
			for (const seg of (r.key ?? '').split('/').filter(Boolean)) open.add((k = k ? `${k}/${seg}` : seg));
		});
	});

	// Opening a page outside the scope drops it.
	$effect(() => {
		const it = currentItem;
		const r = untrack(() => app.treeScope);
		if (it && r && !inReveal(r, keysOf(it))) app.treeScope = null;
	});

	const isOpen = (key: string) => !!filter.trim() || problemsOnly || open.has(key);
	const toggle = (key: string) => (open.has(key) ? open.delete(key) : open.add(key));
	const collapseAll = () => open.clear();
	const expandAll = () => {
		for (const k of allKeys(groups)) open.add(k);
	};
	// Rows indent 12px per level below the type header.
	const indent = (depth: number) => `${8 + depth * 12}px`;

	// Width: dragged on the right edge, 180px to half the window, remembered; double-click resets.
	const WIDTH_KEY = 'loupe.sidebar.width';
	const DEFAULT_W = 240;
	const MIN_W = 180;
	let winW = $state(typeof window !== 'undefined' ? window.innerWidth : 1200);
	let rawW = $state(Number(typeof localStorage !== 'undefined' ? localStorage.getItem(WIDTH_KEY) : NaN) || DEFAULT_W);
	let resizing = $state(false);
	const clampW = (w: number) => Math.round(Math.max(MIN_W, Math.min(w, Math.max(MIN_W, winW / 2))));
	const width = $derived(clampW(rawW));

	function saveW(w: number | null) {
		try {
			if (w === null) localStorage.removeItem(WIDTH_KEY);
			else localStorage.setItem(WIDTH_KEY, String(w));
		} catch {
			/* storage unavailable */
		}
	}
	function rDown(e: PointerEvent) {
		if (e.button !== 0) return;
		resizing = true;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		e.preventDefault();
	}
	function rMove(e: PointerEvent) {
		if (!resizing) return;
		const left = (e.currentTarget as HTMLElement).parentElement!.getBoundingClientRect().left;
		rawW = clampW(e.clientX - left);
	}
	function rUp() {
		if (!resizing) return;
		resizing = false;
		saveW(width);
	}
	function rKey(e: KeyboardEvent) {
		const step = e.shiftKey ? 48 : 16;
		if (e.key === 'ArrowLeft') rawW = clampW(width - step);
		else if (e.key === 'ArrowRight') rawW = clampW(width + step);
		else return;
		e.preventDefault();
		saveW(width);
	}
	function rReset() {
		rawW = DEFAULT_W;
		saveW(null);
	}
</script>

<svelte:window bind:innerWidth={winW} />

{#snippet folder(n: FolderNode, depth: number)}
	{#each n.folders as fo (fo.key)}
		<button class="folder" style:padding-left={indent(depth)} onclick={() => toggle(fo.key)} aria-expanded={isOpen(fo.key)}>
			<span class="caret" class:down={isOpen(fo.key)}></span>
			<span class="ellipsis">{fo.name}</span>
			{#if fo.status}<StatusGlyph status={fo.status} />{/if}
			<span class="muted num count">{fo.count}</span>
		</button>
		{#if isOpen(fo.key)}{@render folder(fo, depth + 1)}{/if}
	{/each}
	{#each n.items as it (it.uniqueId)}
		{@const b = changes.badge(app.projectId, it.uniqueId)}
		{#if macros}
			<a
				class="item"
				style:padding-left={indent(depth)}
				class:sel={it.uniqueId === current}
				href={macroHref(app.projectId!, it.uniqueId)}
				aria-current={it.uniqueId === current ? 'page' : undefined}
			>
				<TypeGlyph type="macro" />
				<span class="ellipsis">{it.name}</span>
			</a>
		{:else}
		<a
			class="item"
			style:padding-left={indent(depth)}
			class:sel={it.uniqueId === current}
			href={nodeHref(app.projectId!, it.uniqueId)}
			aria-current={it.uniqueId === current ? 'page' : undefined}
			use:nodeMenu={it}
		>
			<TypeGlyph type={it.resourceType} live={app.liveStatus(it.uniqueId)} />
			<span class="ellipsis">{it.name}</span>
			{#if ['modified', 'upstream'].includes(app.builds[it.uniqueId]?.state)}
				<span class="build-dot" title={app.builds[it.uniqueId].state === 'modified' ? 'Modified since last successful build' : 'Upstream changed since last successful build'}>●</span>
			{/if}
			{#if b}<ChangeBadge change={b.change} base={b.base} />{/if}
			{#if problemOf(it.status) && !app.liveStatus(it.uniqueId)}<StatusGlyph status={nodeGlyph(it.status, it.resourceType)} />{/if}
		</a>
		{/if}
	{/each}
{/snippet}

<aside class:overlay={!app.wide} class:resizing style:width="{width}px">
	<!-- A focusable separator is the ARIA pattern for a resizable splitter. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="resize"
		role="separator"
		aria-orientation="vertical"
		aria-valuenow={width}
		aria-valuemin={MIN_W}
		aria-valuemax={Math.round(winW / 2)}
		aria-label="Resize sidebar"
		title="Drag to resize, double-click to reset"
		tabindex="0"
		onpointerdown={rDown}
		onpointermove={rMove}
		onpointerup={rUp}
		onpointercancel={rUp}
		ondblclick={rReset}
		onkeydown={rKey}
	></div>
	<div class="tabs views" role="tablist">
		<button role="tab" aria-selected={!macros} class:on={!macros} onclick={() => (sidebarView = 'resources')}>Resources</button>
		<button role="tab" aria-selected={macros} class:on={macros} onclick={() => (sidebarView = 'macros')}>Macros</button>
	</div>
	<div class="filter">
		<input type="search" placeholder={macros ? 'Filter macros' : 'Filter'} bind:value={filter} aria-label={macros ? 'Filter macros' : 'Filter resources'} />
		{#if !macros}
			<button class="ghost tool" class:pressed={onlyProblems} onclick={() => (onlyProblems = !onlyProblems)} aria-pressed={onlyProblems} title="Only problems (error, warn, stale)" aria-label="Only problems">
				<!-- a warning triangle, outlined -->
				<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M6 1.5l4.6 8.5H1.4z" /><path d="M6 5v2.2M6 8.6v.1" /></svg>
			</button>
		{/if}
		<button class="ghost tool" onclick={expandAll} disabled={!!filter.trim() || problemsOnly} title="Expand all" aria-label="Expand all">
			<!-- unfold: arrows pointing apart from a centre line -->
			<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M2 6h8M6 4.2V1M4.2 2.8L6 1l1.8 1.8M6 7.8V11M4.2 9.2L6 11l1.8-1.8" /></svg>
		</button>
		<button class="ghost tool" onclick={collapseAll} disabled={!!filter.trim() || problemsOnly} title="Collapse all" aria-label="Collapse all">
			<!-- fold: arrows pointing together at a centre line -->
			<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M2 6h8M6 1v3.2M4.2 2.4L6 4.2l1.8-1.8M6 11V7.8M4.2 9.6L6 7.8l1.8 1.8" /></svg>
		</button>
	</div>
	{#if scope?.key}
		<div class="scope">
			<span class="muted">In</span>
			<span class="ellipsis">{scope.label}</span>
			<button class="link" onclick={() => (app.treeScope = null)}>Show all</button>
		</div>
	{/if}
	<div class="scroll">
		{#if scope?.key}
			{#if scoped}
				{@render folder(scoped.node, 0)}
			{:else}
				<div class="empty">{problemsOnly ? 'Nothing matches (only problems is on)' : filter.trim() ? 'Nothing matches here' : 'This folder is empty'}</div>
			{/if}
		{:else}
			{#each groups as g (g.type)}
				<button class="head" onclick={() => toggle(g.type)} aria-expanded={isOpen(g.type)}>
					<span class="caret" class:down={isOpen(g.type)}></span>
					<span>{MACRO_GROUPS[g.type] ?? typePlural(g.type)}</span>
					{#if g.root.status}<StatusGlyph status={nodeGlyph(g.root.status, g.type)} />{/if}
					<span class="muted num count">{g.root.count}</span>
				</button>
				{#if isOpen(g.type)}{@render folder(g.root, 1)}{/if}
			{:else}
				<div class="empty">{problemsOnly && !filter.trim() ? 'No problems' : problemsOnly ? 'Nothing matches (only problems is on)' : filter.trim() ? 'Nothing matches' : macros ? 'No macros yet' : 'No resources yet'}</div>
			{/each}
		{/if}
	</div>
</aside>

<style>
	.build-dot { color: var(--warn); font-size: 10px; }
	aside {
		position: relative;
		flex: none;
		display: flex;
		flex-direction: column;
		border-right: 1px solid var(--border);
		background: var(--surface);
		min-height: 0;
	}
	aside.overlay {
		position: absolute;
		top: 0;
		bottom: 0;
		left: 0;
		z-index: 20;
		box-shadow: var(--shadow-overlay);
	}
	aside.resizing {
		user-select: none;
		cursor: col-resize;
	}
	/* 7px hit area over the right border; the border turns accent on hover and while dragging */
	.resize {
		position: absolute;
		top: 0;
		bottom: 0;
		right: -4px;
		width: 7px;
		z-index: 3;
		cursor: col-resize;
		outline: none;
	}
	.resize::after {
		content: '';
		position: absolute;
		top: 0;
		bottom: 0;
		left: 3px;
		width: 0;
	}
	.resize:hover::after,
	.resize:focus-visible::after,
	.resizing .resize::after {
		width: 2px;
		left: 2px;
		background: var(--accent);
	}
	.views {
		padding: 0 12px;
		flex: none;
	}
	.filter {
		padding: 8px;
		display: flex;
		gap: 2px;
		align-items: center;
	}
	.filter input {
		flex: 1;
		min-width: 0;
		margin-right: 4px;
	}
	.tool {
		flex: none;
		width: 24px;
		height: 24px;
		padding: 0;
		display: grid;
		place-items: center;
	}
	.tool svg {
		fill: none;
		stroke: var(--muted);
		stroke-width: 1.3;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.tool:hover:not(:disabled) svg {
		stroke: var(--text);
	}
	/* pressed: an inverted key, so the on state doesn't depend on colour */
	.tool.pressed,
	.tool.pressed:hover:not(:disabled) {
		background: var(--text);
	}
	.tool.pressed svg,
	.tool.pressed:hover:not(:disabled) svg {
		stroke: var(--surface);
	}
	.scope {
		display: flex;
		align-items: center;
		gap: 6px;
		margin: 0 8px 4px;
		padding: 0 4px 0 8px;
		height: var(--row);
		background: var(--raised);
		border-radius: var(--radius);
		font-size: var(--fs-12);
		flex: none;
	}
	.scope .link {
		margin-left: auto;
		flex: none;
		height: 20px;
		padding: 0 6px;
		border: none;
		background: none;
		color: var(--accent);
		font-size: var(--fs-12);
	}
	.scope .link:hover {
		text-decoration: underline;
		background: none;
	}
	.scroll {
		overflow-y: auto;
		flex: 1;
		padding: 0 4px 8px;
	}
	.head,
	.folder,
	.item {
		display: flex;
		align-items: center;
		gap: 6px;
		width: 100%;
		height: var(--row);
		padding: 0 8px;
		border: none;
		background: none;
		border-radius: var(--radius);
		text-align: left;
		color: var(--text);
	}
	.head {
		font-weight: 600;
		margin-top: 4px;
	}
	.count {
		margin-left: auto;
		font-weight: 400;
		font-size: var(--fs-12);
	}
	.folder {
		color: var(--muted);
	}
	.item:hover,
	.head:hover,
	.folder:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.item.sel {
		background: var(--selected);
		box-shadow: inset 3px 0 var(--accent);
	}
	.caret {
		width: 8px;
		height: 8px;
		flex: none;
		border-right: 1.4px solid var(--muted);
		border-bottom: 1.4px solid var(--muted);
		transform: rotate(-45deg) scale(0.75);
		transition: transform 0.1s;
	}
	.caret.down {
		transform: rotate(45deg) scale(0.75);
	}
</style>
