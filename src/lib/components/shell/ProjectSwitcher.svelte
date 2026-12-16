<script lang="ts">
	import { goto } from '$app/navigation';
	import { app } from '#lib/stores/app.svelte.ts';
	import { homeHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let active = $state(0);
	const current = $derived(app.projects.find((p) => p.id === app.projectId));
	const items = $derived([...app.projects.map((p) => ({ id: p.id, label: p.name, href: homeHref(p.id), p })), { id: -1, label: 'All projects', href: '/', p: null }]);

	$effect(() => {
		if (app.switcherOpen) active = Math.max(0, items.findIndex((i) => i.id === app.projectId));
	});

	function pick(i: number) {
		app.switcherOpen = false;
		goto(items[i].href);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') active = (active + 1) % items.length;
		else if (e.key === 'ArrowUp') active = (active - 1 + items.length) % items.length;
		else if (e.key === 'Enter') pick(active);
		else if (e.key === 'Escape') app.switcherOpen = false;
		else return;
		e.preventDefault();
		e.stopPropagation();
	}

	function focusOnMount(el: HTMLElement) {
		el.focus();
	}
</script>

<div class="wrap">
	<a class="name" href={app.projectId != null ? homeHref(app.projectId) : '/'}>{current?.name ?? 'project'}</a>
	<button class="ghost chev" aria-label="Switch project" aria-expanded={app.switcherOpen} onclick={() => (app.switcherOpen = !app.switcherOpen)}>
		<svg width="10" height="10" viewBox="0 0 10 10"><path d="M2 3.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
	</button>
	{#if app.switcherOpen}
		<div class="backdrop" role="presentation" onclick={() => (app.switcherOpen = false)}></div>
		<div class="menu" role="listbox" tabindex="-1" {onkeydown} use:focusOnMount aria-label="Projects">
			{#each items as it, i (it.id)}
				<button role="option" aria-selected={i === active} class:on={i === active} class:sep={it.id === -1} onclick={() => pick(i)} onmouseenter={() => (active = i)}>
					<span class="ellipsis">{it.label}</span>
					{#if it.p}
						{#if it.p.running}<StatusGlyph status="running" />{:else if it.p.latestRun}<StatusGlyph status={it.p.latestRun.status} />{/if}
					{/if}
				</button>
			{/each}
		</div>
	{/if}
</div>

<style>
	/* one bordered split control: the name opens the project home, the chevron the switcher */
	.wrap {
		position: relative;
		display: flex;
		align-items: center;
		flex: none;
		max-width: 220px;
		height: 26px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
	}
	.name {
		font-weight: 600;
		color: var(--text);
		padding: 0 8px;
		height: 100%;
		display: flex;
		align-items: center;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
		border-radius: 3px 0 0 3px;
	}
	.name:hover {
		text-decoration: none;
		background: var(--raised);
	}
	.name:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -1px;
	}
	.chev {
		flex: none;
		height: 100%;
		padding: 0 6px;
		color: var(--muted);
		border-left: 1px solid var(--border);
		border-radius: 0 3px 3px 0;
	}
	.chev:hover:not(:disabled),
	.chev[aria-expanded='true'] {
		color: var(--text);
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 30;
	}
	.menu {
		position: absolute;
		top: 30px;
		left: 0;
		width: 240px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		padding: 4px;
		z-index: 31;
		outline: none;
	}
	.menu button {
		display: flex;
		width: 100%;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		border: none;
		background: none;
		height: var(--row);
		text-align: left;
	}
	.menu button.on {
		background: var(--selected);
		box-shadow: inset 3px 0 var(--accent);
		font-weight: 600;
	}
	.menu button.sep {
		border-top: 1px solid var(--border);
		border-radius: 0;
		color: var(--muted);
	}
</style>
