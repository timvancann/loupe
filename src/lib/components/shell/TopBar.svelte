<script lang="ts">
	import { afterNavigate, beforeNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import { app } from '#lib/stores/app.svelte.ts';
	import { fullCrumbs, onlySelf, type Crumb } from '#lib/stores/crumbs.ts';
	import { rememberPage } from '#lib/recent.ts';
	import { keysText } from '#lib/keys.ts';
	import { changesHref, healthHref, homeHref, lineageHref, runsHref, sqlHref } from '#lib/paths.ts';
	import NavIcon from './NavIcon.svelte';
	import { runAction } from '#lib/actions.ts';
	import logo from '#lib/assets/favicon.svg';
	import ProjectSwitcher from './ProjectSwitcher.svelte';
	import RunPill from './RunPill.svelte';

	const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
	const pid = $derived(app.projectId);
	const onProject = $derived(page.url.pathname.startsWith('/project/'));
	const path = $derived(page.url.pathname);
	const crumbs = $derived(pid != null ? fullCrumbs(path, pid, app.crumbs) : app.crumbs);
	// on a section page its own crumb alone repeats the active tab: show none
	const shown = $derived(onlySelf(crumbs, path) ? [] : crumbs);
	const keysOf = (id: string) => keysText(id, isMac);

	// Back and forward are off at the ends of history, where the webview tells (Navigation API).
	type Nav = EventTarget & { canGoBack: boolean; canGoForward: boolean };
	const nav = typeof window !== 'undefined' ? ((window as unknown as { navigation?: Nav }).navigation ?? null) : null;
	let canBack = $state(true);
	let canForward = $state(true);
	const syncHistory = () => {
		if (!nav) return;
		canBack = nav.canGoBack;
		canForward = nav.canGoForward;
	};
	$effect(() => {
		syncHistory();
		nav?.addEventListener('currententrychange', syncHistory);
		return () => nav?.removeEventListener('currententrychange', syncHistory);
	});
	let sidebarButton = $state<HTMLButtonElement>();
	afterNavigate(() => {
		syncHistory();
		if (!app.wide) app.sidebarPref = 'auto';
	});

	function closeSidebar(e: KeyboardEvent) {
		if (e.key !== 'Escape' || e.defaultPrevented || app.wide || !app.sidebarVisible) return;
		if (app.paletteOpen || app.switcherOpen || app.shortcutsOpen || document.querySelector('[role="dialog"], [role="menu"]')) return;
		app.sidebarPref = 'auto';
		sidebarButton?.focus();
		e.preventDefault();
	}

	// A page's crumbs belong to it: drop them when leaving, so the next page never shows the last one's.
	beforeNavigate(({ from, to }) => {
		if (from?.url.pathname !== to?.url.pathname) app.crumbs = [];
	});

	// Remember the page for the palette's recent list, once it names itself: its own crumbs, or a
	// section page's crumb (not the section crumb a sub-page shows before its own arrive).
	$effect(() => {
		const last = crumbs.at(-1);
		if (pid == null || !last || !path.startsWith(homeHref(pid))) return;
		if (!app.crumbs.length && !onlySelf(crumbs, path)) return;
		rememberPage(pid, {
			href: path,
			label: last.label,
			trail: crumbs
				.slice(0, -1)
				.map((c) => c.label)
				.join(' / ')
		});
	});

	/** A folder crumb scopes the sidebar to its folder, opening the sidebar if needed. */
	function reveal(c: Crumb) {
		if (!c.reveal) return;
		app.treeScope = c.reveal;
		if (!app.sidebarVisible) app.sidebarPref = 'open';
	}
</script>

<svelte:window onkeydown={closeSidebar} />

<header>
	{#if onProject && pid != null}
		<div class="history">
			<button class="ghost hist" onclick={() => history.back()} disabled={!canBack} title="Back ({keysOf('back')})" aria-label="Back">
				<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M7.5 2.5L4 6l3.5 3.5" /></svg>
			</button>
			<button class="ghost hist" onclick={() => history.forward()} disabled={!canForward} title="Forward ({keysOf('forward')})" aria-label="Forward">
				<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M4.5 2.5L8 6 4.5 9.5" /></svg>
			</button>
		</div>
		<button class="ghost hist" bind:this={sidebarButton} aria-expanded={app.sidebarVisible}
			aria-label="Toggle resources sidebar" title="Resources and macros ({keysOf('toggle-sidebar')})"
			onclick={() => app.toggleSidebar()}>
			<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" aria-hidden="true">
				<rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
				<path d="M6 3v10" />
				{#if app.sidebarVisible}<path stroke-width="2" d="M4 4v8" />{/if}
			</svg>
		</button>
		<ProjectSwitcher />
		<nav aria-label="Project">
			<a href={homeHref(pid)} class:on={path === homeHref(pid)} aria-current={path === homeHref(pid) ? 'page' : undefined}><span><NavIcon name="overview" />Overview</span></a>
			<a href={runsHref(pid)} class:on={path.startsWith(runsHref(pid))} aria-current={path.startsWith(runsHref(pid)) ? 'page' : undefined}><span><NavIcon name="runs" />Runs</span></a>
			<a href={sqlHref(pid)} class:on={path === sqlHref(pid)} aria-current={path === sqlHref(pid) ? 'page' : undefined}><span><NavIcon name="sql" />SQL</span></a>
			<a href={lineageHref(pid)} class:on={path === lineageHref(pid)} aria-current={path === lineageHref(pid) ? 'page' : undefined}><span><NavIcon name="lineage" />Lineage</span></a>
			<a href={changesHref(pid)} class:on={path === changesHref(pid)} aria-current={path === changesHref(pid) ? 'page' : undefined}><span><NavIcon name="changes" />Changes</span></a>
			<a href={healthHref(pid)} class:on={path === healthHref(pid)} aria-current={path === healthHref(pid) ? 'page' : undefined}><span><NavIcon name="health" />Health</span></a>
		</nav>
		<ol class="crumbs ellipsis">
			{#each shown as c, i (i)}
				{@const last = i === shown.length - 1}
				<li class:last>
					{#if c.href}
						<a href={c.href} aria-current={last ? 'page' : undefined}>{c.label}</a>
					{:else if c.reveal}
						<button class="crumb" onclick={() => reveal(c)} title="Show {c.reveal.label} in the sidebar">{c.label}</button>
					{:else}
						{c.label}
					{/if}
				</li>
			{/each}
		</ol>
	{:else}
		<a class="brand" href="/"><img src={logo} width="26" height="26" alt="" />Loupe</a>
		<div class="spacer"></div>
	{/if}
	{#if onProject}
		<button class="search" onclick={() => app.openPalette()}>
			<NavIcon name="search" /><span>Search</span><kbd>{keysOf('search')}</kbd>
		</button>
		<RunPill />
	{/if}
	<button class="ghost settings" aria-label="Settings" title="Settings ({keysOf('settings')})" onclick={() => runAction({ type: 'settings' })}>
		<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
			<path d="M10 2h4l.7 2.7 2 .9 2.5-1.3 2.5 3.5-2 2 .3 2.2 2 1.8-1.6 4-2.9-.3-1.7 1.4-.2 2.7H9l-.6-2.8-2-1.2-2.7.5L2 14l2-2-.1-2.1-1.7-2L5 4.4l2.4 1.1 2-.9Z"/>
			<circle cx="12" cy="12" r="3.5"/>
		</svg>
		<span>Settings</span>
	</button>
</header>

<style>
	header {
		height: var(--bar-h);
		flex: none;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 8px;
		border-bottom: 1px solid var(--border);
		background: var(--surface);
		min-width: 0;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--fs-15);
		font-weight: 600;
		color: var(--text);
		padding: 0 8px;
	}
	.spacer {
		flex: 1;
	}
	/* Tabs: hover fills the label, the active one gets the tab bar's own underline. */
	nav {
		display: flex;
		align-self: stretch;
		gap: 2px;
		flex: none;
		padding-right: 8px;
		margin-right: 4px;
		border-right: 1px solid var(--border);
		/* the divider stops short of the header's edges */
		margin-block: 8px;
	}
	nav a {
		display: flex;
		align-items: center;
		margin-block: -8px;
		color: var(--text);
		cursor: pointer;
		border-bottom: 2px solid transparent;
		border-top: 2px solid transparent;
	}
	nav a span {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 3px 8px;
		border-radius: var(--radius);
	}
	nav a:hover {
		text-decoration: none;
	}
	nav a:hover span {
		background: var(--raised);
	}
	nav a.on {
		font-weight: 600;
		color: var(--accent);
		border-bottom-color: currentColor;
	}
	nav a:focus-visible {
		outline: none;
	}
	nav a:focus-visible span {
		outline: 2px solid var(--accent);
	}
	.crumbs {
		flex: 1;
		display: flex;
		list-style: none;
		margin: 0;
		padding: 0 0 0 4px;
		color: var(--muted);
	}
	.crumbs li {
		flex: none;
		white-space: nowrap;
	}
	.crumbs li.last {
		flex: 0 1 auto;
		overflow: hidden;
		text-overflow: ellipsis;
		color: var(--text);
	}
	.crumbs li + li::before {
		content: '/';
		padding: 0 6px;
		color: var(--muted);
	}
	.crumbs a,
	.crumb {
		color: var(--muted);
	}
	.crumbs li.last a {
		color: var(--text);
	}
	.crumb {
		height: auto;
		padding: 0;
		border: none;
		background: none;
		font: inherit;
	}
	.crumb:hover:not(:disabled) {
		background: none;
		text-decoration: underline;
	}
	.history {
		display: flex;
		flex: none;
	}
	.hist {
		width: 24px;
		height: 24px;
		padding: 0;
		display: grid;
		place-items: center;
	}
	.settings { display: inline-flex; gap: 5px; align-items: center; flex: none; }
	@media (max-width: 1040px) { .settings span { display: none; } }
	.hist svg {
		fill: none;
		stroke: var(--muted);
		stroke-width: 1.5;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.hist:hover:not(:disabled) svg {
		stroke: var(--text);
	}
	.search {
		flex: none;
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--muted);
		background: var(--bg);
		width: 180px;
	}
	.search span {
		margin-right: auto;
	}
	@media (max-width: 1199px) {
		nav :global(svg) {
			display: none;
		}
	}
	@media (max-width: 1080px) {
		.search {
			width: auto;
		}
		.search :global(svg) {
			display: none;
		}
	}
	@media (max-width: 960px) {
		nav a span {
			padding-inline: 5px;
		}
		.search kbd {
			display: none;
		}
	}
</style>
