<script lang="ts">
	// Bundled IBM Plex (the app is offline, so no font CDN).
	import '@fontsource/ibm-plex-sans/400.css';
	import '@fontsource/ibm-plex-sans/500.css';
	import '@fontsource/ibm-plex-sans/600.css';
	import '@fontsource/ibm-plex-mono/400.css';
	import '@fontsource/ibm-plex-mono/500.css';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { onMount } from 'svelte';
	import { afterNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import { app } from '#lib/stores/app.svelte.ts';
	import { isTypingTarget, matchKey } from '#lib/keys.ts';
	import { selectFieldText } from '#lib/selectText.ts';
	import { runAction } from '#lib/actions.ts';
	import { LAST_PAGE_KEY } from '#lib/paths.ts';
	import { agents } from '#lib/stores/agents.svelte.ts';
	import BuildComparison from '#lib/components/model/BuildComparison.svelte';
	import Settings from '#lib/components/shell/Settings.svelte';
	import TopBar from '#lib/components/shell/TopBar.svelte';
	import SearchPalette from '#lib/components/shell/SearchPalette.svelte';
	import ShortcutsSheet from '#lib/components/shell/ShortcutsSheet.svelte';
	import Toast from '#lib/components/common/Toast.svelte';
	import ContextMenu from '#lib/components/common/ContextMenu.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
	let width = $state(1400);
	$effect(() => {
		app.wide = width >= 1000;
	});

	const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

	onMount(() => {
		app.init();
		const select = (e: KeyboardEvent) => {
			if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && !e.isComposing && e.key.toLowerCase() === 'a' && selectFieldText()) {
				e.preventDefault();
				e.stopPropagation();
			}
		};
		window.addEventListener('keydown', select, true);
		// Reopen the last project page on start (only on the first load at the root).
		const last = localStorage.getItem(LAST_PAGE_KEY);
		if (page.url.pathname === '/' && last?.startsWith('/project/')) goto(last, { replace: true });
		return () => window.removeEventListener('keydown', select, true);
	});

	afterNavigate(({ to }) => {
		if (to?.url.pathname.startsWith('/project/')) localStorage.setItem(LAST_PAGE_KEY, to.url.pathname + to.url.search);
	});

	/**
	 * No webview menu (Back, Reload) outside our own: only text fields, editors and a text
	 * selection keep the native one, for copy and paste.
	 */
	function oncontextmenu(e: MouseEvent) {
		const t = e.target;
		if (isTypingTarget(t) || (t instanceof Element && t.closest('.cm-editor'))) return;
		if (!(window.getSelection()?.isCollapsed ?? true)) return;
		e.preventDefault();
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.defaultPrevented || e.isComposing) return;
		const pg = app.page;
		const overlay = app.paletteOpen || app.switcherOpen || app.shortcutsOpen;
		const a = matchKey(e, {
			inInput: isTypingTarget(e.target) || overlay,
			model: !!pg?.model,
			tabs: pg ? (pg.tabs ?? pg.model) : false,
			codeTab: pg?.codeTab,
			pending: app.pendingVerb,
			ctrlIsMod: !isMac
		});
		if (!a) return;
		e.preventDefault();
		runAction(a);
	}
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>loupe</title>
</svelte:head>
<svelte:window bind:innerWidth={width} {onkeydown} {oncontextmenu} />

<div class="app">
	<TopBar />
	<div class="body">{@render children()}</div>
</div>
{#if app.paletteOpen}
	<SearchPalette />
{/if}
{#if app.shortcutsOpen}
	<ShortcutsSheet />
{/if}
{#if app.comparing && app.projectId != null}
	<BuildComparison node={app.comparing} projectId={app.projectId} />
{/if}
{#if agents.settingsOpen}<Settings />{/if}
<Toast />
<ContextMenu />

<style>
	.app {
		display: flex;
		flex-direction: column;
		height: 100vh;
		min-width: 0;
	}
	.body {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
</style>
