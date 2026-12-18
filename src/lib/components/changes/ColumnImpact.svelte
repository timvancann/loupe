<script lang="ts">
	import { api, type ChangeNode } from '#lib/api.ts';
	import { nodeHref, testHref } from '#lib/paths.ts';
	import type { CompareView } from '#lib/compare.ts';
	import { impactOptions } from '#lib/columnImpact.ts';

	let { roots, pid, compare }: { roots: ChangeNode[]; pid: number; compare: CompareView | null } = $props();
	const choices = $derived(roots
		.filter((n) => n.resourceType !== 'exposure' && n.change !== 'deleted' && n.change !== 'disabled')
		.map((n) => ({ ...n, changes: impactOptions(n, compare?.nodes.get(n.uniqueId)?.result) })));
	const count = $derived(choices.filter((n) => n.changes.length).length);
	let dialog = $state<HTMLDialogElement>();
	let selected = $state('');
	let column = $state('');
	const model = $derived(choices.find((n) => n.uniqueId === selected));
	let trace = $state.raw<ReturnType<typeof api.columnLineage> | null>(null);
	let traced = $state('');

	function inspect(name: string) {
		column = name;
		traced = name.trim();
		trace = traced ? api.columnLineage(pid, selected, traced) : null;
	}

	function choose(uid: string) {
		selected = uid;
		const changes = model?.changes;
		inspect(changes?.find((c) => c.kind !== 'added')?.name ?? changes?.[0]?.name ?? '');
	}

	function open() {
		choose((choices.find((n) => n.changes.length) ?? choices[0]).uniqueId);
		dialog?.showModal();
	}
</script>

{#if choices.length}
	<button class="ghost trigger" onclick={open}>Column impact{count ? ' · ' + count + (count === 1 ? ' asset' : ' assets') : ''}</button>
	<dialog bind:this={dialog} aria-labelledby="impact-title" onkeydown={(e) => e.stopPropagation()} onclose={() => trace = null}>
		<header>
			<h2 id="impact-title">Column impact</h2>
			<button onclick={() => dialog?.close()}>Close</button>
		</header>
		<select value={selected} aria-label="Changed asset" onchange={(e) => choose(e.currentTarget.value)}>
			{#each choices as c}
				<option value={c.uniqueId}>{c.uniqueId}{c.changes.length ? ' · ' + c.changes.length + (c.changes.length === 1 ? ' change' : ' changes') : ''}</option>
			{/each}
		</select>
		{#if model}
			<p class="muted">Manifest changes reflect declarations. A rename appears as a removal and an addition. SQL edits can change undeclared columns.</p>
			<div class="options">
				{#each model.changes as c}
					<button class="ghost" aria-pressed={traced === c.name} onclick={() => inspect(c.name)}>
						<span class="mono">{c.name}</span>
						<span>{c.kind === 'retyped' ? c.before + ' → ' + c.after : c.kind}</span>
						<span class="muted">{c.source}</span>
					</button>
				{:else}
					<p>No column changes detected. Enter a column to check its consumers.</p>
				{/each}
			</div>
			<form onsubmit={(e) => { e.preventDefault(); inspect(column); }}>
				<input type="text" aria-label="Column to trace" placeholder="Current or previous column name" bind:value={column} />
				<button disabled={!column.trim()}>Trace</button>
			</form>
			{#if trace}
				{#await trace}
					<p role="status">Tracing consumers…</p>
				{:then result}
					<h3>Consumers of <span class="mono">{traced}</span></h3>
					{#if !result.available}
						<p>{result.reason}</p>
					{:else if result.consumers.length === 1}
						<p>No downstream columns recorded.</p>
					{/if}
					{#if result.available}
						<p class="muted">Saved lineage may be incomplete or out of date, especially for removed columns.</p>
					{/if}
					{#if result.consumers.some((c) => c.exposures.length)}
						<p class="muted">Exposures depend on the asset and may use other columns.</p>
					{/if}
					{#each result.consumers as c, i}
						{#if i || c.tests.length || c.exposures.length}
							<div class="consumer">
								<a class="mono" href={nodeHref(pid, c.node, 'lineage', c.column)}>{c.node}.{c.column}</a>
								{#each c.tests as test}
									<a href={testHref(pid, c.node, test)}>Test · {test.split('.').slice(2, -1).join('.') || test}</a>
								{/each}
								{#each c.exposures as id}
									<a href={nodeHref(pid, id)}>Exposure · {id}</a>
								{/each}
							</div>
						{/if}
					{/each}
				{:catch error}
					<p role="alert">{String(error)}</p>
				{/await}
			{/if}
		{/if}
	</dialog>
{/if}

<style>
	.trigger { height: 22px; color: var(--accent); font-size: var(--fs-12); }
	dialog {
		width: min(560px, 90vw);
		max-height: 82vh;
		background: var(--surface);
		color: var(--text);
		border: 1px solid var(--border);
		border-radius: 12px;
		padding: 20px;
		white-space: normal;
		font-weight: 400;
		line-height: 1.5;
		overflow-wrap: anywhere;
	}
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	header, form { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
	h2 { margin: 0; }
	h3 { margin: 16px 0 0; }
	header, .options { margin-bottom: 12px; }
	select { width: 100%; }
	input { flex: 1; min-width: 0; }
	.options { max-height: 20vh; overflow: auto; }
	.options button {
		display: grid;
		grid-template-columns: 1fr 1fr auto;
		text-align: left;
		height: auto;
		width: 100%;
		padding: 6px;
		white-space: normal;
	}
	.options button[aria-pressed='true'] { background: var(--bg); color: var(--accent); }
	.consumer { padding: 8px 0; border-top: 1px solid var(--border-subtle); }
	.consumer a { display: block; }
	.consumer a + a { margin-left: 12px; }
</style>
