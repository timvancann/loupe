<script lang="ts">
	// The app's one context menu (opened through #lib/contextMenu.svelte.ts). One level of
	// submenus. Keys: arrows move, Right or Enter opens a submenu, Left closes it, Esc closes, Tab
	// closes. Closes on a click outside, scroll, wheel, resize and when the window loses focus.
	// Kept inside the window.
	import { tick } from 'svelte';
	import { closeMenu, menu, type MenuItem } from '#lib/contextMenu.svelte.ts';

	let wrapEl = $state<HTMLDivElement>();
	let rootEl = $state<HTMLDivElement>();
	let subEl = $state<HTMLDivElement>();
	let sub = $state<number | null>(null);
	let pos = $state({ x: 0, y: 0 });
	let subPos = $state<{ x: number; y: number } | null>(null);
	const m = $derived(menu.open);
	const GAP = 4;

	const buttons = (panel: HTMLElement) => [...panel.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]')];
	const clamp = (v: number, size: number, max: number) => Math.max(GAP, Math.min(v, max - size - GAP));

	$effect(() => {
		const o = menu.open;
		sub = null;
		subPos = null;
		if (!o) return;
		pos = { x: o.x, y: o.y };
		tick().then(() => {
			if (!rootEl || menu.open !== o) return;
			const r = rootEl.getBoundingClientRect();
			pos = { x: clamp(o.x, r.width, innerWidth), y: clamp(o.y, r.height, innerHeight) };
			if (o.keyboard) buttons(rootEl)[0]?.focus();
			else rootEl.focus({ preventScroll: true });
		});
	});

	// close on anything that moves the page under the menu
	$effect(() => {
		if (!m) return;
		const close = (e: Event) => {
			if (e.target instanceof Node && wrapEl?.contains(e.target)) return;
			closeMenu();
		};
		const blur = () => closeMenu();
		// capture: the lineage pane stops pointer events from bubbling
		addEventListener('pointerdown', close, true);
		addEventListener('scroll', close, true);
		addEventListener('wheel', close, { capture: true, passive: true });
		addEventListener('resize', blur);
		addEventListener('blur', blur);
		return () => {
			removeEventListener('pointerdown', close, true);
			removeEventListener('scroll', close, true);
			removeEventListener('wheel', close, { capture: true });
			removeEventListener('resize', blur);
			removeEventListener('blur', blur);
		};
	});

	async function openSub(i: number, focusFirst: boolean) {
		if (sub !== i) {
			sub = i;
			subPos = null;
			await tick();
		}
		if (!rootEl || !subEl) return;
		const item = rootEl.querySelector(`[data-i="${i}"]`)?.getBoundingClientRect();
		const r = rootEl.getBoundingClientRect();
		const s = subEl.getBoundingClientRect();
		if (!item) return;
		// beside the parent, flipped to the left when there is no room on the right; the first
		// item level with its parent (the panel has 4px padding and a 1px border)
		const x = r.right + s.width + GAP <= innerWidth ? r.right - 2 : r.left - s.width + 2;
		subPos = { x: clamp(x, s.width, innerWidth), y: clamp(item.top - 5, s.height, innerHeight) };
		if (!focusFirst) return;
		// a hidden panel cannot take focus: wait for it to be shown
		await tick();
		if (subEl) buttons(subEl)[0]?.focus();
	}

	function closeSub() {
		const i = sub;
		sub = null;
		subPos = null;
		if (i !== null) rootEl?.querySelector<HTMLButtonElement>(`[data-i="${i}"]`)?.focus();
	}

	function choose(it: MenuItem, i?: number) {
		if (it.items && i !== undefined) return void openSub(i, true);
		closeMenu(true);
		it.run?.();
	}

	function onkeydown(e: KeyboardEvent) {
		// the menu owns the keyboard while open: no app shortcuts behind it
		e.stopPropagation();
		const panel = (e.target as HTMLElement).closest<HTMLElement>('.panel');
		if (!panel) return;
		const inSub = panel === subEl;
		const list = buttons(panel);
		const at = list.indexOf(document.activeElement as HTMLButtonElement);
		const focus = (i: number) => list[(i + list.length) % list.length]?.focus();
		switch (e.key) {
			case 'ArrowDown':
				focus(at + 1);
				break;
			case 'ArrowUp':
				focus(at < 0 ? -1 : at - 1);
				break;
			case 'Home':
				focus(0);
				break;
			case 'End':
				focus(-1);
				break;
			case 'ArrowRight': {
				const i = Number(list[at]?.dataset.i);
				if (!inSub && m?.items[i]?.items) openSub(i, true);
				break;
			}
			case 'ArrowLeft':
				if (inSub) closeSub();
				break;
			case 'Escape':
				if (inSub) closeSub();
				else closeMenu(true);
				break;
			case 'Tab':
				closeMenu(true);
				break;
			default:
				return;
		}
		e.preventDefault();
	}

</script>

{#snippet item(it: MenuItem, i: number, parent: boolean)}
	{#if it.divider}<div class="sep" role="separator"></div>{/if}
	<button
		role="menuitem"
		tabindex="-1"
		data-i={i}
		class:open={parent && sub === i}
		aria-haspopup={it.items ? 'menu' : undefined}
		aria-expanded={it.items ? sub === i : undefined}
		onclick={() => choose(it, parent ? i : undefined)}
		onpointermove={(e) => {
			const b = e.currentTarget;
			if (document.activeElement !== b) b.focus({ preventScroll: true });
			if (parent && it.items) openSub(i, false);
			else if (parent && sub !== null) {
				sub = null;
				subPos = null;
			}
		}}
	>
		<span class="label">{it.label}</span>
		{#if it.hint}<span class="hint mono">{it.hint}</span>{/if}
		{#if it.items}
			<svg class="chev" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2l3 3-3 3" /></svg>
		{/if}
	</button>
{/snippet}

{#if m}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="ctx" bind:this={wrapEl} {onkeydown} oncontextmenu={(e) => e.preventDefault()}>
		<div class="panel" role="menu" tabindex="-1" bind:this={rootEl} style:left="{pos.x}px" style:top="{pos.y}px">
			{#each m.items as it, i (i)}{@render item(it, i, true)}{/each}
		</div>
		{#if sub !== null && m.items[sub]?.items}
			<div
				class="panel"
				role="menu"
				tabindex="-1"
				aria-label={m.items[sub].label}
				bind:this={subEl}
				style:left="{subPos?.x ?? 0}px"
				style:top="{subPos?.y ?? 0}px"
				style:visibility={subPos ? 'visible' : 'hidden'}
			>
				{#each m.items[sub].items ?? [] as it, i (i)}{@render item(it, i, false)}{/each}
			</div>
		{/if}
	</div>
{/if}

<style>
	.panel {
		position: fixed;
		z-index: 60;
		min-width: 180px;
		max-width: 360px;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		outline: none;
	}
	button {
		display: flex;
		align-items: center;
		gap: 16px;
		width: 100%;
		height: var(--row);
		border: none;
		background: none;
		text-align: left;
	}
	button:focus,
	button.open {
		background: var(--raised);
		outline: none;
	}
	.label {
		flex: 1;
	}
	.hint {
		color: var(--muted);
		font-size: var(--fs-12);
		overflow: hidden;
		text-overflow: ellipsis;
		max-width: 180px;
	}
	.chev {
		flex: none;
		fill: none;
		stroke: var(--muted);
		stroke-width: 1.4;
	}
	.sep {
		height: 1px;
		margin: 4px 6px;
		background: var(--border);
	}
</style>
