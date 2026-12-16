<script lang="ts">
	// Compare with another run: status and duration side by side, "fails here, passes there" first.
	// The picker starts on the newest prod run covering the same nodes (compare_default).
	import { api, type CompareDefault, type NodeResult, type RunSummary } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { changeText, compareRuns, flagText } from '#lib/runLog.ts';
	import { formatDuration, formatTime } from '#lib/format.ts';
	import { nodeHref, runHref, runResultHref } from '#lib/paths.ts';
	import { NOISE } from '#lib/insights.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	let { pid, run, results, runs }: { pid: number; run: RunSummary; results: NodeResult[]; runs: RunSummary[] } = $props();

	let other = $state<number | null>(null);
	let picked = $state(false);
	/** why the picker started where it did (ruling 25) */
	let why = $state.raw<CompareDefault | null>(null);
	let loadedDefault = $state(false);
	let there = $state.raw<NodeResult[] | null>(null);
	let onlyFlagged = $state(false);

	const choices = $derived(runs.filter((r) => r.id !== run.id && r.status !== 'running'));

	// the default, once per run
	$effect(() => {
		const id = run.id;
		picked = false;
		other = null;
		why = null;
		loadedDefault = false;
		api.compareDefault(id).then(
			(d) => {
				if (run.id !== id) return;
				why = d;
				loadedDefault = true;
				if (!picked) other = d?.runId ?? null;
			},
			(e) => app.error(e)
		);
	});
	$effect(() => {
		const id = other;
		there = null;
		if (id == null) return;
		api.getRun(id).then(
			(r) => {
				if (other === id) there = r.results;
			},
			(e) => app.error(e)
		);
	});

	const otherRun = $derived(runs.find((r) => r.id === other) ?? null);
	const rows = $derived(there ? compareRuns(results, there) : []);
	const flagged = $derived(rows.filter((r) => r.flag).length);
	const shown = $derived(onlyFlagged ? rows.filter((r) => r.flag) : rows);
	// source, status and time first: the command is the long part and may be cut
	const label = (r: RunSummary) => `#${r.id} ${r.source}, ${r.status}${r.startedAt ? `, ${formatTime(r.startedAt)}` : ''}: ${r.command}`;
</script>

<div class="cv">
	<div class="bar">
		<label class="pick">
			Compare with
			<select
				value={other ?? ''}
				onchange={(e) => {
					picked = true;
					other = e.currentTarget.value ? Number(e.currentTarget.value) : null;
				}}
			>
				<option value="">Pick a run</option>
				{#each choices as r (r.id)}<option value={r.id}>{label(r)}</option>{/each}
			</select>
		</label>
		{#if otherRun}<a href={runHref(pid, otherRun.id)}>Open run #{otherRun.id}</a>{/if}
		{#if why && other === why.runId}
			<span class="muted num">Picked: the newest {why.source} run sharing {why.shared} of {why.total} nodes</span>
		{/if}
		{#if there}
			<label><input type="checkbox" bind:checked={onlyFlagged} /> Only status changes</label>
			<span class="muted num">{flagged ? `${flagged} ${flagged === 1 ? 'node changed' : 'nodes changed'} status` : 'No node changed status'}, {rows.length} nodes</span>
		{/if}
	</div>
	{#if other == null}
		<EmptyState
			title="No run to compare with"
			hint={loadedDefault && !picked
				? 'No prod or other-source run shares at least half of this run\'s nodes. Pick a run above.'
				: 'Pick a run above. loupe starts on the newest prod run sharing at least half of the nodes.'}
		/>
	{:else if !there}
		<Skeleton rows={8} label="Loading run #{other}" />
	{:else if !shown.length}
		<EmptyState title="Nothing to compare" hint={onlyFlagged ? 'Every node in both runs has the same status.' : 'Neither run has node results.'} />
	{:else}
		<div class="scroll">
			<table class="grid">
				<thead>
					<tr>
						<th>Node</th>
						<th>This run</th>
						<th class="right">Duration</th>
						<th>Run #{other}</th>
						<th class="right">Duration</th>
						<th class="right">Change</th>
					</tr>
				</thead>
				<tbody>
					{#each shown as r (r.uniqueId)}
						<tr>
							<td>
								<span class="name"><TypeGlyph type={r.resourceType} /> <a href={nodeHref(pid, r.uniqueId)}>{r.name}</a></span>
								{#if r.flag}<span class="flag" class:err={r.flag === 'failsHere'} class:ok={r.flag === 'failsThere'}>{flagText(r)}</span>{/if}
							</td>
							<td>
								{#if r.here}<a class="st" href={runResultHref(pid, run.id, r.uniqueId)}><StatusGlyph status={r.here.status} /> {r.here.status}</a>{:else}<span class="muted">not in this run</span>{/if}
							</td>
							<td class="num right">{r.here ? formatDuration(r.here.executionTime) : ''}</td>
							<td>
								{#if r.there}<a class="st" href={runResultHref(pid, other, r.uniqueId)}><StatusGlyph status={r.there.status} /> {r.there.status}</a>{:else}<span class="muted">not in run #{other}</span>{/if}
							</td>
							<td class="num right">{r.there ? formatDuration(r.there.executionTime) : ''}</td>
							<td class="num right">{changeText(r.change, NOISE)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</div>

<style>
	.cv {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 16px;
		padding: 8px 16px;
	}
	.bar label {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.pick select {
		width: auto;
		max-width: min(640px, 60vw);
	}
	.scroll {
		flex: 1;
		overflow: auto;
	}
	th:first-child,
	td:first-child {
		padding-left: 16px;
	}
	.name,
	.st {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.st {
		color: var(--text);
	}
	.flag {
		margin-left: 8px;
		font-size: var(--fs-12);
		font-weight: 600;
	}
	.flag.err {
		color: var(--err);
	}
	.flag.ok {
		color: var(--ok);
	}
	.right {
		text-align: right;
	}
</style>
