<script lang="ts">
	import { api, type RunSummary } from '#lib/api.ts';
	import { priorOutcomes, tracePaths } from '#lib/failureTrace.ts';
	import { nodeHref, runResultHref } from '#lib/paths.ts';
	import type { FailureRow } from '#lib/runs.ts';

	let { run, failures }: { run: RunSummary; failures: FailureRow[] } = $props();
	const pid = $derived(run.projectId);
	const errors = $derived(failures.filter((f) => f.result.status !== 'warn'));
	let dialog = $state<HTMLDialogElement>()!;
	let selected = $state('');
	let shown = $state(20);
	function selectFailure(id: string) {
		selected = id;
		shown = 20;
		dialog.scrollTop = 0;
	}
	const current = $derived(errors.find((f) => f.result.uniqueId === selected));
	const shared = $derived.by(() => {
		const counts = new Map<string, number>();
		for (const f of errors) for (const r of f.skipped) counts.set(r.uniqueId, (counts.get(r.uniqueId) ?? 0) + 1);
		return counts;
	});

	async function inspect(f: FailureRow, summary: RunSummary) {
		const id = f.result.uniqueId;
		const project = summary.projectId;
		const [graph, history] = await Promise.allSettled([
			api.getLineage(project, id, 100, 100),
			api.nodeHistory(project, id)
		]);
		const lineage = graph.status === 'fulfilled' ? graph.value : null;
		const names = new Map(lineage?.nodes.map((n) => [n.uniqueId, n.name]));
		const { up, down } = tracePaths(id, lineage?.edges ?? []);
		return {
			mapped: names.has(id),
			path: (ids: string[] | null) => ids?.map((uid) => names.get(uid) ?? uid).join(' → '),
			up, down,
			exposures: lineage?.nodes.filter((n) => n.resourceType === 'exposure' && down.has(n.uniqueId)) ?? [],
			prior: history.status === 'fulfilled' ? priorOutcomes(history.value, summary) : null
		};
	}
	const analysis = $derived(current ? inspect(current, run) : null);
</script>

{#if errors.length}
	<button class="ghost" onclick={() => {
		selectFailure(errors.reduce((a, b) => a.skipped.length >= b.skipped.length ? a : b).result.uniqueId);
		dialog.showModal();
	}}>Trace failures</button>
	<dialog bind:this={dialog} onclose={() => selected = ''} onkeydown={(e) => e.stopPropagation()} aria-labelledby="trace-title">
		<header>
			<h2 id="trace-title">Trace failures · Run #{run.id}</h2>
			<button onclick={() => dialog.close()}>Close</button>
		</header>
		{#if current && analysis}
			<label>Failure
				<select value={selected} onchange={(e) => selectFailure(e.currentTarget.value)}>
					{#each errors as f}
						<option value={f.result.uniqueId}>{f.result.name}{f.skipped.length ? ' · ' + f.skipped.length + ' skipped downstream' : ''}</option>
					{/each}
				</select>
			</label>
			<p class="mono">{current.cause || current.result.status}</p>
			{#await analysis}
				<p role="status">Tracing dependencies…</p>
			{:then trace}
				{@const upstream = errors.filter((f) => trace.up.has(f.result.uniqueId))}
				{@const prior = trace.prior}
				{#if prior?.total}
					<p>{prior.failed} failures in {prior.total} prior pass/fail results from {run.source} across targets.
						{#if prior.lastSuccess != null}
							<a href={runResultHref(pid, prior.lastSuccess, selected)} onclick={() => dialog.close()}>Last success #{prior.lastSuccess}</a>
						{/if}
					</p>
				{:else}
					<p class="muted">No earlier pass/fail history available from {run.source}.</p>
				{/if}
				{#if upstream.length}
					<h3>Check upstream first</h3>
					{#each upstream as f}
						<button class="ghost path" onclick={() => selectFailure(f.result.uniqueId)}>{trace.path(trace.up.get(f.result.uniqueId))}</button>
					{/each}
				{:else if trace.mapped}
					<p>No upstream failures found in the traced dependencies.</p>
				{:else}
					<p class="muted">Dependency paths unavailable for this result.</p>
				{/if}
				{#if current.skipped.length}
					<h3>Skipped downstream · {current.skipped.length}</h3>
					{#each current.skipped.slice(0, shown) as r}
						<div>
							<a href={runResultHref(pid, run.id, r.uniqueId)} onclick={() => dialog.close()}>{trace.path(trace.down.get(r.uniqueId)) ?? r.name}</a>
							{#if (shared.get(r.uniqueId) ?? 0) > 1}<span class="muted"> · downstream of {shared.get(r.uniqueId)} failures</span>{/if}
						</div>
					{/each}
					{#if current.skipped.length > shown}
						<button class="ghost" onclick={() => shown += 20}>Show more skipped results</button>
					{/if}
				{/if}
				{#if trace.exposures.length}
					<h3>Potentially affected exposures · {trace.exposures.length}</h3>
					{#each trace.exposures as n}
						<div><a href={nodeHref(pid, n.uniqueId)} onclick={() => dialog.close()}>{trace.path(trace.down.get(n.uniqueId))}</a></div>
					{/each}
				{/if}
				<p class="muted">Paths use today’s project graph, up to 100 steps each way. They can differ from this run and don’t prove causation. Downstream tests are listed without paths.</p>
			{/await}
		{/if}
	</dialog>
{/if}

<style>
	dialog {
		background: var(--surface);
		color: var(--text);
		border: 1px solid var(--border);
		border-radius: 12px;
		padding: 0 22px 10px;
		width: min(580px, 90vw);
		max-height: 80vh;
		line-height: 1.65;
		overflow-wrap: anywhere;
	}
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	header, label { display: flex; align-items: center; gap: 12px; }
	header { position: sticky; top: 0; background: var(--surface); padding: 18px 0; justify-content: space-between; }
	h2 { margin: 0; }
	h3 { margin: 14px 0 4px; font-size: inherit; }
	select { flex: 1; min-width: 0; }
	.mono { color: var(--err); }
	.path { display: block; white-space: normal; height: auto; text-align: left; color: var(--accent); padding: 0; }
</style>
