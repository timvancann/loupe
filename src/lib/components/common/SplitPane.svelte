<script lang="ts">
	// Top and bottom panes with a draggable horizontal splitter. The split is a fraction of the
	// height, remembered in localStorage under `key`.
	import type { Snippet } from 'svelte';

	let {
		key,
		initial = 0.45,
		minPx = 80,
		top,
		bottom
	}: { key: string; initial?: number; minPx?: number; top: Snippet; bottom: Snippet } = $props();

	const storageKey = $derived(`loupe.split.${key}`);
	let host: HTMLDivElement;
	let height = $state(0);
	let ratio = $state(read());
	let dragging = $state(false);

	function read(): number {
		const v = Number(typeof localStorage !== 'undefined' ? localStorage.getItem(`loupe.split.${key}`) : NaN);
		return v > 0 && v < 1 ? v : initial;
	}

	const clamp = (r: number) => {
		if (!height) return r;
		const min = Math.min(minPx / height, 0.5);
		return Math.min(1 - min, Math.max(min, r));
	};
	const topPx = $derived(Math.round(clamp(ratio) * height));

	function save() {
		try {
			localStorage.setItem(storageKey, String(clamp(ratio)));
		} catch {
			/* storage unavailable */
		}
	}

	function down(e: PointerEvent) {
		if (e.button !== 0) return;
		dragging = true;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		e.preventDefault();
	}
	function move(e: PointerEvent) {
		if (!dragging || !height) return;
		const rect = host.getBoundingClientRect();
		ratio = clamp((e.clientY - rect.top) / height);
	}
	function up() {
		if (!dragging) return;
		dragging = false;
		save();
	}
	function key_(e: KeyboardEvent) {
		const step = e.shiftKey ? 0.1 : 0.03;
		if (e.key === 'ArrowUp') ratio = clamp(clamp(ratio) - step);
		else if (e.key === 'ArrowDown') ratio = clamp(clamp(ratio) + step);
		else return;
		e.preventDefault();
		save();
	}
</script>

<div class="split" class:dragging bind:this={host} bind:clientHeight={height}>
	<div class="top" style:height={height ? `${topPx}px` : `${initial * 100}%`}>{@render top()}</div>
	<!-- A focusable separator is the ARIA pattern for a resizable splitter. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="bar"
		role="separator"
		aria-orientation="horizontal"
		aria-valuenow={Math.round(clamp(ratio) * 100)}
		aria-valuemin={0}
		aria-valuemax={100}
		aria-label="Resize panels"
		tabindex="0"
		onpointerdown={down}
		onpointermove={move}
		onpointerup={up}
		onpointercancel={up}
		onkeydown={key_}
	></div>
	<div class="bottom">{@render bottom()}</div>
</div>

<style>
	.split {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.split.dragging {
		cursor: row-resize;
		user-select: none;
	}
	.top {
		flex: none;
		min-height: 0;
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}
	.bottom {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	/* 1px line with a 7px hit area */
	.bar {
		flex: none;
		height: 7px;
		margin: -3px 0;
		position: relative;
		z-index: 2;
		cursor: row-resize;
		outline: none;
	}
	.bar::after {
		content: '';
		position: absolute;
		left: 0;
		right: 0;
		top: 3px;
		height: 1px;
		background: var(--border);
	}
	.bar:hover::after,
	.bar:focus-visible::after,
	.dragging .bar::after {
		background: var(--accent);
		height: 2px;
	}
</style>
