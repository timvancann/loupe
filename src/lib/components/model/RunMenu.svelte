<script lang="ts">
	// "[Build v scope: only]": runs the chosen verb with the chosen scope. The b / r / t keys open
	// the same scope picker as a popover (u / o / d / Enter).
	import { app } from '#lib/stores/app.svelte.ts';
	import { onDismiss } from '#lib/dismiss.ts';
	import type { Scope, Verb } from '#lib/keys.ts';

	let { onrun }: { onrun: (verb: Verb, scope: Scope) => void } = $props();

	let verb = $state<Verb>('build');
	let scope = $state<Scope>('only');
	let open = $state(false);
	$effect(() => onDismiss(() => (open = false)));

	const VERBS: { v: Verb; key: string }[] = [
		{ v: 'build', key: 'b' },
		{ v: 'run', key: 'r' },
		{ v: 'test', key: 't' }
	];
	const SCOPES: { s: Scope; key?: string }[] = [
		{ s: 'upstream', key: 'u' },
		{ s: 'only', key: 'o' },
		{ s: 'downstream', key: 'd' },
		{ s: 'both' }
	];
	const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

	function pickScope(s: Scope) {
		const v = app.pendingVerb;
		app.pendingVerb = null;
		if (v) {
			verb = v;
			scope = s;
			onrun(v, s);
		}
	}
</script>

<div class="wrap">
	<div class="split">
		<button class="main" onclick={() => onrun(verb, scope)} title="{cap(verb)} with scope {scope}">
			<span>{cap(verb)}</span><span class="muted">scope: {scope}</span>
		</button>
		<button class="chev" aria-label="Choose command and scope" aria-expanded={open} onclick={() => (open = !open)}>
			<svg width="10" height="10" viewBox="0 0 10 10"><path d="M2 3.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
		</button>
	</div>
	{#if open}
		<div class="backdrop" role="presentation" onclick={() => (open = false)}></div>
		<div class="menu">
			<div class="label muted">Command</div>
			{#each VERBS as o (o.v)}
				<button class:on={verb === o.v} onclick={() => (verb = o.v)}>{cap(o.v)}<kbd>{o.key}</kbd></button>
			{/each}
			<div class="label muted">Scope</div>
			{#each SCOPES as o (o.s)}
				<button class:on={scope === o.s} onclick={() => (scope = o.s)}>{cap(o.s)}{#if o.key}<kbd>{o.key}</kbd>{/if}</button>
			{/each}
		</div>
	{/if}
	{#if app.pendingVerb}
		<div class="menu picker" role="dialog" aria-label="Pick scope">
			<div class="label">{cap(app.pendingVerb)}: pick a scope</div>
			{#each SCOPES as o (o.s)}
				<button onclick={() => pickScope(o.s)}>{cap(o.s)}{#if o.key}<kbd>{o.key}</kbd>{/if}</button>
			{/each}
			<div class="label muted">Enter runs only, Esc cancels</div>
		</div>
	{/if}
</div>

<style>
	.wrap {
		position: relative;
	}
	/* one bordered 26px control (the height of a plain button) cut in two by a 1px divider */
	.split {
		display: flex;
		height: 26px;
		box-sizing: border-box;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		overflow: hidden;
	}
	.split button {
		height: 100%;
		border: none;
		border-radius: 0;
		display: inline-flex;
		align-items: center;
	}
	.main {
		gap: 6px;
	}
	.split .chev {
		border-left: 1px solid var(--border);
		padding: 0 7px;
		color: var(--muted);
	}
	.chev svg {
		display: block;
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 30;
	}
	.menu {
		position: absolute;
		right: 0;
		top: 30px;
		width: 200px;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 31;
	}
	.menu button {
		display: flex;
		justify-content: space-between;
		align-items: center;
		width: 100%;
		border: none;
		background: none;
		height: var(--row);
	}
	.menu button:hover,
	.menu button.on {
		background: var(--raised);
	}
	.menu button.on {
		font-weight: 600;
	}
	.label {
		font-size: var(--fs-12);
		padding: 6px 10px 2px;
	}
	.picker .label:first-child {
		font-weight: 600;
	}
</style>
