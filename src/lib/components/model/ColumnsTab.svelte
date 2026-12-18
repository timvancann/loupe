<script lang="ts">
	import { page } from '$app/state';
	import RuleTarget from './RuleTarget.svelte';
	// Columns: name, type, drift, description, constraints, tests. Clicking a column opens its
	// lineage. When column lineage is unavailable (dbt-oss) a single line says so, with Refresh
	// lineage. Drift comes from the Health page's last drift check; tests are the ones attached to
	// this node, matched to a column by the column they test.
	import { goto } from '$app/navigation';
	import { api, type ColumnLineage, type DriftRow, type HealthState, type NodeDetail, type TestInfo } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { healthHref, nodeHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import LineageNotice from '#lib/components/lineage/LineageNotice.svelte';
	import MetaList from '#lib/components/common/MetaList.svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { testsByColumn } from '#lib/columns.ts';

	let { node, pid }: { node: NodeDetail; pid: number } = $props();
	let lineage = $state.raw<ColumnLineage | null>(null);
	let health = $state.raw<HealthState | null>(null);
	// a failed health read must not look like "no drift"
	let healthError = $state<string | null>(null);
	// Columns whose meta is expanded below their row.
	const openMeta = new SvelteSet<string>();
	const toggleMeta = (name: string) => (openMeta.has(name) ? openMeta.delete(name) : openMeta.add(name));

	$effect(() => {
		void app.version;
		const first = node.columns[0]?.name;
		if (!first) return;
		api.columnLineage(pid, node.uniqueId, first).then((l) => (lineage = l), () => (lineage = null));
	});
	$effect(() => {
		void app.version;
		const p = pid;
		api.getHealth(p).then(
			(h) => p === pid && ((health = h), (healthError = null)),
			(e) => p === pid && ((health = null), (healthError = String(e)))
		);
	});

	const key = (s: string) => s.toLowerCase();
	/** missing in the warehouse, or a type that differs from the YAML, by column */
	const drift = $derived.by(() => {
		const m = new Map<string, DriftRow>();
		for (const r of health?.drift?.payload.rows ?? [])
			if (r.uniqueId === node.uniqueId && r.column && (r.kind === 'missingInWarehouse' || r.kind === 'typeDiffers')) m.set(key(r.column), r);
		return m;
	});
	/** documented in YAML but missing in the warehouse: rows the table would otherwise not have */
	const columns = $derived([
		...node.columns,
		...[...drift.values()]
			.filter((r) => r.kind === 'missingInWarehouse' && !node.columns.some((c) => key(c.name) === key(r.column!)))
			.map((r) => ({ name: r.column!, dataType: r.yamlType, description: '', tests: [], meta: {}, constraints: [] }))
	]);
	const testsOf = $derived(testsByColumn(node.uniqueId, node.tests));
	const label = (t: TestInfo) => t.testName ?? t.name;
	const focusColumn = $derived(page.url.searchParams.get('column')?.toLowerCase());
	function reveal(row: HTMLTableRowElement, selected: boolean) {
		const update = (active: boolean) => {
			if (active) row.scrollIntoView({ block: 'center' });
		};
		update(selected);
		return { update };
	}
	const anyConstraints = $derived(columns.some((c) => c.constraints.length));
</script>

<div class="tab">
	{#if lineage && !lineage.available}
		<LineageNotice {lineage} {pid} />
	{/if}
	{#if healthError}
		<p class="healtherr"><StatusGlyph status="error" size={10} /> Health unavailable, so drift is not shown: {healthError}</p>
	{/if}
	{#if columns.length}
		<table class="grid">
			<thead>
				<tr>
					<th>Name</th><th>Type</th><th>Drift</th><th>Description</th>{#if anyConstraints}<th>Constraints</th>{/if}<th>Tests</th>
				</tr>
			</thead>
			<tbody>
				{#each columns as c (c.name)}
					{@const d = drift.get(key(c.name))}
					{@const selected = focusColumn === key(c.name)}
					<tr class="click" class:selected use:reveal={selected} onclick={() => goto(nodeHref(pid, node.uniqueId, 'lineage', c.name))} title="Show lineage of {c.name}">
						<td class="mono">
							<span class="cname">
								{c.name}
								{#if Object.keys(c.meta).length}
									<button
										class="ghost chip metachip"
										aria-expanded={openMeta.has(c.name)}
										title="Show meta of {c.name}"
										onclick={(e) => (e.stopPropagation(), toggleMeta(c.name))}>meta</button
									>
								{/if}
							</span>
						</td>
						<td class="mono muted">{c.dataType ?? ''}</td>
						<td class="drift">
							{#if d}
								<a href={healthHref(pid, 'drift')} onclick={(e) => e.stopPropagation()} title="From the last drift check on the Health page">
									<StatusGlyph status="warn" size={10} />
									{#if d.kind === 'missingInWarehouse'}
										missing in warehouse
									{:else}
										<span class="mono">{d.warehouseType}</span> in warehouse, <span class="mono">{d.yamlType}</span> in YAML
									{/if}
								</a>
							{/if}
						</td>
						<td class:muted={!c.description}>{c.description || 'No description'}</td>
						{#if anyConstraints}
							<td>
								<span class="tags">
									{#each c.constraints as k}<span class="chip mono">{k}</span>{/each}
									{#each node.rules.filter(r => !r.testId && r.target && r.columns.some(col => key(col) === key(c.name))) as rule}
										<RuleTarget {rule} {pid} />
									{/each}
								</span>
							</td>
						{/if}
						<td>
							<span class="tags">
								{#each testsOf.get(key(c.name)) ?? [] as t (t.uniqueId)}
									<span class="chip" title={t.name}><StatusGlyph status={app.liveStatus(t.uniqueId) ?? t.status ?? 'never'} size={10} />&nbsp;{label(t)}</span>
									{@const rule = node.rules.find(r => r.testId === t.uniqueId)}
									{#if rule}<RuleTarget {rule} {pid} />{/if}
								{/each}
							</span>
						</td>
					</tr>
					{#if openMeta.has(c.name)}
						<tr class="metarow">
							<td colspan={anyConstraints ? 6 : 5}><MetaList meta={c.meta} /></td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>
	{:else}
		<div class="empty">No columns documented or found in the catalog.</div>
	{/if}
</div>

<style>
	tr.selected td { background: var(--raised); box-shadow: inset 0 -1px var(--accent); }
	.tab {
		overflow-y: auto;
		flex: 1;
		min-height: 0;
	}
	.healtherr {
		margin: 0;
		padding: 6px 16px;
		font-size: var(--fs-12);
		color: var(--err);
		overflow-wrap: anywhere;
	}
	table td:first-child,
	table th:first-child {
		padding-left: 16px;
	}
	.cname {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.metachip {
		height: 18px;
		padding: 0 6px;
		font-size: var(--fs-11);
		font-family: inherit;
	}
	.metachip[aria-expanded='true'] {
		background: var(--raised);
		font-weight: 600;
	}
	tr.metarow td {
		padding: 4px 16px 10px 32px;
		background: var(--surface);
	}
	.tags {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
	}
	.drift a {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--warn);
		font-size: var(--fs-12);
		white-space: nowrap;
	}
</style>
