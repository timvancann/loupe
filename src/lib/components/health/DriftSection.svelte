<script lang="ts">
	// Schema drift: grouped by model, filtered by kind (undocumented off unless picked) and folder.
	// The catalog's age and whether it is out of date sit above the results.
	import type { DriftKind, DriftPayload, HealthResult } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { formatAge } from '#lib/format.ts';
	import { DRIFT_KINDS, driftCounts, driftFolders, driftLabel, filterDrift, groupDrift } from '#lib/health.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { result, pid }: { result: HealthResult<DriftPayload> | null; pid: number } = $props();

	let kind = $state<DriftKind | null>(null);
	let folder = $state('');
	const rows = $derived(result?.payload.rows ?? []);
	const counts = $derived(driftCounts(rows));
	const folders = $derived(driftFolders(rows));
	const groups = $derived(groupDrift(filterDrift(rows, kind, folder || null)));
	// mismatches warn; not built yet is a node that never ran; not documented is no problem, no glyph
	const glyph = (k: DriftKind) => (k === 'notBuilt' ? 'never' : k === 'undocumented' ? 'none' : 'warn');
</script>

{#if result}
	{@const p = result.payload}
	<p class="muted">
		{#if p.catalogAt}catalog generated {formatAge(p.catalogAt, app.now)}{:else}no catalog yet{/if}
		{#if p.stale}<span class="stale"><StatusGlyph status="stale" size={11} /> out of date: some of these nodes were built after the catalog</span>{/if}
	</p>
	{#if rows.length}
		<div class="filters">
			<div class="seg" role="group" aria-label="Filter by kind">
				{#each DRIFT_KINDS as d (d.kind)}
					<button class:on={kind === d.kind} disabled={!counts[d.kind]} onclick={() => (kind = kind === d.kind ? null : d.kind)}>
						<StatusGlyph status={glyph(d.kind)} size={10} />
						<span class="num">{d.label} {counts[d.kind]}</span>
					</button>
				{/each}
			</div>
			{#if folders.length > 1}
				<select bind:value={folder} aria-label="Folder">
					<option value="">All folders</option>
					{#each folders as f (f)}<option value={f}>{f}</option>{/each}
				</select>
			{/if}
		</div>
		{#each groups as g (g.uniqueId)}
			<div class="group">
				<div class="model"><a href={nodeHref(pid, g.uniqueId, 'columns')}>{g.name}</a> <span class="mono muted path ellipsis">{g.path ?? ''}</span></div>
				{#each g.rows as r, i (i)}
					<div class="row">
						<span class="g"><StatusGlyph status={glyph(r.kind)} /></span>
						<span class="kind" class:muted={r.kind === 'undocumented'}>{driftLabel(r.kind)}</span>
						<span class="mono">{r.column ?? ''}</span>
						{#if r.kind === 'typeDiffers'}
							<span class="mono muted">YAML {r.yamlType}, warehouse {r.warehouseType}</span>
						{:else if r.yamlType || r.warehouseType}
							<span class="mono muted">{r.yamlType ?? r.warehouseType}</span>
						{/if}
					</div>
				{/each}
			</div>
		{:else}
			<p class="muted">{kind ? `Nothing ${driftLabel(kind)}` : 'No drift in documented columns.'}{counts.undocumented && !kind ? ` ${counts.undocumented} undocumented ${counts.undocumented === 1 ? 'column is' : 'columns are'} filtered out.` : ''}</p>
		{/each}
	{:else}
		<p class="muted">The warehouse matches the YAML.</p>
	{/if}
{:else}
	<p class="muted">Not run yet. Drift compares the YAML with the catalog; Refresh catalog writes one with <span class="mono">dbt docs generate --write-catalog</span>.</p>
{/if}

<style>
	p {
		margin: 4px 0;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 12px;
	}
	.stale {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--text);
	}
	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 8px 0;
	}
	.seg button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.group {
		border-top: 1px solid var(--border);
		padding: 4px 0;
	}
	.model {
		display: flex;
		align-items: baseline;
		gap: 12px;
		height: var(--row);
		align-items: center;
		font-weight: 600;
		min-width: 0;
	}
	.path {
		font-weight: 400;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--table-row);
		padding-left: 12px;
		white-space: nowrap;
		min-width: 0;
	}
	.kind {
		width: 120px;
		flex: none;
	}
	.g {
		display: inline-flex;
		width: 12px;
		flex: none;
	}
</style>
