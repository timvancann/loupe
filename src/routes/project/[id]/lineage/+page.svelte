<script lang="ts">
	// Lineage of a selector (ruling 16): `?select=` is resolved with `dbt ls` and every node it
	// selects is drawn, with the edges between them. The URL holds the selector, so back and
	// forward step through earlier ones.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type Lineage } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { lineageHref, nodeHref } from '#lib/paths.ts';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';
	import SelectorLineage from '#lib/components/lineage/SelectorLineage.svelte';

	const pid = $derived(Number(page.params.id));
	const select = $derived(page.url.searchParams.get('select')?.trim() ?? '');
	let draft = $state(page.url.searchParams.get('select') ?? '');
	let lineage = $state.raw<Lineage | null>(null);
	let error = $state<string | null>(null);
	let loading = $state(false);

	const EXAMPLES = ['state:modified+', '+resource_type:exposure', 'config.materialized:table'];

	$effect(() => {
		app.crumbs = [];
	});

	// keep the field in step with back and forward
	$effect(() => {
		draft = select;
	});

	$effect(() => {
		void app.version;
		const [p, s] = [pid, select];
		if (!s) {
			lineage = null;
			error = null;
			return;
		}
		loading = true;
		api.selectLineage(p, s).then(
			(l) => {
				if (p !== pid || s !== select) return;
				lineage = l;
				error = null;
				loading = false;
			},
			(e) => {
				if (p !== pid || s !== select) return;
				lineage = null;
				error = String(e);
				loading = false;
			}
		);
	});

	function submit(e?: SubmitEvent) {
		e?.preventDefault();
		const s = draft.trim();
		if (s !== select) goto(lineageHref(pid, s || undefined));
	}
	function example(s: string) {
		draft = s;
		submit();
	}
</script>

<div class="page">
	<form class="selector" onsubmit={submit}>
		<label for="select" class="muted">Select</label>
		<input id="select" class="mono" bind:value={draft} placeholder="a dbt selector, such as state:modified+ or tag:daily" spellcheck="false" autocomplete="off" />
		<button class="primary" type="submit" disabled={loading}>Show</button>
		{#if loading}<span class="muted">Resolving with dbt ls...</span>{/if}
	</form>
	{#if error}
		<div class="notice err">
			<span class="reason">{error}</span>
		</div>
	{/if}
	{#if loading && !lineage}
		<Skeleton rows={6} label="Resolving the selector" />
	{:else if lineage && lineage.nodes.length}
		<SelectorLineage {lineage} onopen={(id) => goto(nodeHref(pid, id))} />
	{:else if lineage}
		<EmptyState title="Nothing selected" hint="dbt ls found no models, sources, seeds, snapshots or exposures for {select}." />
	{:else if !select && !loading}
		<div class="start">
			<EmptyState
				title="Lineage of a selection"
				hint="Type a dbt selector to see every node it selects and how they connect. state: selectors compare against the production manifest set in the project's defer settings."
			/>
			<div class="examples">
				<span class="muted">Try</span>
				{#each EXAMPLES as s (s)}<button class="mono" onclick={() => example(s)} title="Show the lineage of {s}">{s}</button>{/each}
			</div>
		</div>
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.selector {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
	}
	.selector input {
		flex: 1;
		max-width: 560px;
	}
	.err .reason {
		color: var(--err);
		white-space: pre-wrap;
	}
	.start {
		display: flex;
		flex-direction: column;
		align-items: center;
	}
	.examples {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
		justify-content: center;
	}
	.examples button {
		font-size: var(--fs-12);
	}
</style>
