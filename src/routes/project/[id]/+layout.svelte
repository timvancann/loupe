<script lang="ts">
	import { page } from '$app/state';
	import { app } from '#lib/stores/app.svelte.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import ResourceTree from '#lib/components/shell/ResourceTree.svelte';
	import CommandBar from '#lib/components/shell/CommandBar.svelte';
	import RunDrawer from '#lib/components/shell/RunDrawer.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
	const pid = $derived(Number(page.params.id));

	$effect(() => {
		if (Number.isFinite(pid)) app.openProject(pid);
	});
	$effect(() => {
		changes.start();
	});
</script>

<div class="shell">
	{#if app.sidebarVisible}
		<ResourceTree />
		{#if !app.wide}<div class="scrim" role="presentation" onclick={() => (app.sidebarPref = 'auto')}></div>{/if}
	{/if}
	<main>
		{#if app.detail?.indexError || app.detail?.parseError}
			<div class="banner">
				<StatusGlyph status="warn" />
				<span class="ellipsis">{app.detail.parseError ?? app.detail.indexError}</span>
			</div>
		{/if}
		{@render children()}
	</main>
</div>
{#if app.drawerOpen}<RunDrawer />{/if}
<CommandBar />

<style>
	.shell {
		position: relative;
		flex: 1;
		min-height: 0;
		display: flex;
	}
	main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		min-height: 0;
	}
	.scrim {
		position: absolute;
		inset: 0;
		z-index: 19;
	}
	.banner {
		display: flex;
		gap: 8px;
		align-items: center;
		padding: 6px 16px;
		border-bottom: 1px solid var(--border);
		color: var(--warn);
		flex: none;
	}
</style>
