<script lang="ts">
	// Lineage toolbar "Show" menu: which resource types are in view (left-out types keep their
	// connections as dashed via edges), and the trace presets.
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import { onDismiss } from '#lib/dismiss.ts';

	let { types, only, focusName, onchange, ontrace }: {
		/** offered types with how many of each the view has loaded */
		types: { type: string; count: number }[];
		/** null: all types */
		only: Set<string> | null;
		focusName: string;
		onchange: (only: Set<string> | null) => void;
		ontrace: (dir: 'up' | 'down') => void;
	} = $props();

	let open = $state(false);
	$effect(() => onDismiss(() => (open = false)));

	const PLURAL: Record<string, string> = { model: 'Models', source: 'Sources', seed: 'Seeds', snapshot: 'Snapshots', exposure: 'Exposures' };
	const label = (t: string) => PLURAL[t] ?? t.charAt(0).toUpperCase() + t.slice(1).replaceAll('_', ' ') + 's';
	const summary = $derived(
		!only ? 'all' : only.size === 0 ? 'none' : only.size <= 2 ? [...only].map(label).join(', ').toLowerCase() : `${only.size} of ${types.length}`
	);

	function toggle(type: string) {
		const next = new Set(only ?? types.map((t) => t.type));
		if (next.has(type)) next.delete(type);
		else next.add(type);
		onchange(types.every((t) => next.has(t.type)) ? null : next);
	}

	function trace(dir: 'up' | 'down') {
		open = false;
		ontrace(dir);
	}
</script>

<svelte:window
	onkeydown={(e) => {
		if (open && e.key === 'Escape') {
			open = false;
			e.stopPropagation();
		}
	}}
/>

<div class="wrap">
	<button class="trigger" class:active={!!only} aria-expanded={open} aria-haspopup="true" onclick={() => (open = !open)} title="Choose which resource types are shown">
		Show: <span class:muted={!only}>{summary}</span>
		<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 3.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
	</button>
	{#if open}
		<div class="backdrop" role="presentation" onclick={() => (open = false)}></div>
		<div class="menu" role="dialog" aria-label="Shown resource types">
			<div class="label muted">Trace from {focusName}</div>
			<button class="item" onclick={() => trace('up')} title="Load all upstream and show only sources, intermediates as dashed edges">
				Trace to sources
			</button>
			<button class="item" onclick={() => trace('down')} title="Load all downstream and show only exposures, intermediates as dashed edges">
				Trace to exposures
			</button>
			<div class="label muted">Types (hidden ones keep their links as dashed edges)</div>
			{#each types as t (t.type)}
				<label class="item check">
					<input type="checkbox" checked={!only || only.has(t.type)} onchange={() => toggle(t.type)} />
					<TypeGlyph type={t.type} colored />
					<span class="name">{label(t.type)}</span>
					<span class="muted num">{t.count}</span>
				</label>
			{/each}
			<button class="item" disabled={!only} onclick={() => onchange(null)}>Show all types</button>
		</div>
	{/if}
</div>

<style>
	.wrap {
		position: relative;
	}
	.trigger {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.trigger.active {
		background: var(--raised);
		font-weight: 600;
	}
	.trigger svg {
		color: var(--muted);
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 30;
	}
	.menu {
		position: absolute;
		left: 0;
		top: 30px;
		width: 260px;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 31;
		font-weight: 400;
	}
	.item {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		border: none;
		background: none;
		height: var(--row);
		padding: 0 10px;
		border-radius: 3px;
		cursor: pointer;
		text-align: left;
	}
	.item:hover:not(:disabled) {
		background: var(--raised);
	}
	.check input {
		margin: 0;
	}
	.name {
		flex: 1;
	}
	.label {
		font-size: var(--fs-12);
		padding: 8px 10px 2px;
	}
</style>
