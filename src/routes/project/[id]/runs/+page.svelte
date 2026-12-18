<script lang="ts">
	// Runs: status, command, target, defer, duration, counts, started. Enter opens, R reruns.
	import { afterNavigate, goto, replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type ArtifactLocation, type RunSummary } from '#lib/api.ts';
	import { runMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { insightsHref, runHref, runResultHref } from '#lib/paths.ts';
	import { formatAge, formatDuration, secondsBetween } from '#lib/format.ts';
	import { formatCounts } from '#lib/status.ts';
	import { listShortcut } from '#lib/keys.ts';
	import { filterBySource, isImported, sourceOptions, sourceWarning } from '#lib/sources.ts';
	import { durationDelta, formatDelta } from '#lib/runs.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import LocationsPopover from '#lib/components/runs/LocationsPopover.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	const pid = $derived(Number(page.params.id));
	let runs = $state.raw<RunSummary[]>([]);
	let loaded = $state(false);
	let loadError = $state<string | null>(null);
	const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
	let filter = $state<'all' | 'success' | 'error' | 'cancelled'>('all');
	const source = $derived(app.historySource[pid] ?? 'all');
	let active = $state(0);
	let locations = $state.raw<ArtifactLocation[]>([]);
	let syncing = $state(false);
	let sourcesOpen = $state(false);
	let sourceError = $state('');
	let loadedSourcesFor = $state<number>();
	const warnings = $derived(locations.map(sourceWarning).filter(Boolean));
	afterNavigate(() => {
		if (page.url.searchParams.get('sources') !== 'open') return;
		sourcesOpen = true;
		const url = new URL(page.url.href);
		url.searchParams.delete('sources');
		replaceState(url, page.state);
	});

	$effect(() => {
		void app.version;
		const id = pid;
		loadRuns(id);
		let current = true;
		api.listLocations(id).then((l) => {
			if (!current) return;
			locations = l;
			sourceError = '';
			loadedSourcesFor = id;
		}, (e) => { if (!current) return;
			sourceError = String(e);
			loadedSourcesFor = id; });
		return () => { current = false; };
	});
	$effect(() => {
		app.crumbs = [];
	});

	let generation = 0;
	function loadRuns(id: number) {
		const request = ++generation;
		api.listRuns(id).then(
			(r) => {
				if (id !== pid || request !== generation) return;
				runs = r;
				loaded = true;
				loadError = null;
			},
			(e) => {
				if (id !== pid || request !== generation) return;
				loaded = true;
				loadError = String(e);
			}
		);
	}

	const sources = $derived(sourceOptions(locations, runs));
	$effect(() => {
		// a removed location's filter falls back to all
		if (loaded && loadedSourcesFor === pid && !sourceError && !loadError && source !== 'all' && !sources.includes(source)) app.historySource[pid] = 'all';
	});
	const lastSync = $derived(locations.length === 1 ? locations[0].lastSuccessAt : null);

	async function sync() {
		const id = pid;
		syncing = true;
		try {
			const r = await api.syncLocations(id);
			if (r.imported) app.notify(`Imported ${r.imported} ${r.imported === 1 ? 'run' : 'runs'}`);
			if (r.firstError && r.skippedFiles) app.error(`${r.skippedFiles} ${r.skippedFiles === 1 ? 'file' : 'files'} skipped: ${r.firstError}`);
			if (id === pid) {
				const refreshed = await api.listLocations(id);
				if (id !== pid) return;
				locations = refreshed;
				sourceError = '';
				loadRuns(id);
			}
		} catch (e) {
			if (id === pid) sourceError = String(e);
		} finally {
			syncing = false;
		}
	}

	const allRuns = $derived.by(() => {
		const active = app.active[pid] ?? {};
		const pending = Object.values(active).map(r => r.summary).reverse();
		return [...pending, ...runs.filter(r => !active[r.id] && r.projectId === pid)];
	});
	const shown = $derived(filterBySource(filter === 'all' ? allRuns : allRuns.filter((r) => r.status === filter), source));

	function onkeydown(e: KeyboardEvent) {
		if (!listShortcut(e) || sourcesOpen || app.paletteOpen || app.switcherOpen || app.shortcutsOpen) return;
		const r = shown[active];
		if (e.key === 'ArrowDown') active = Math.max(0, Math.min(shown.length - 1, active + 1));
		else if (e.key === 'ArrowUp') active = Math.max(0, active - 1);
		else if (e.key === 'Enter' && r) goto(runHref(pid, r.id));
		else if (e.key === 'R' && r && !isImported(r)) app.run(r.command);
		else return;
		e.preventDefault();
	}
</script>

<svelte:window {onkeydown} />

<div class="page">
	<div class="bar">
		<div class="seg" role="group" aria-label="Filter by status">
			{#each ['all', 'success', 'error', 'cancelled'] as const as f (f)}
				<button class:on={filter === f} onclick={() => ((filter = f), (active = 0))}>
					{#if f !== 'all'}<StatusGlyph status={f} size={10} />{/if}
					{f === 'all' ? 'All' : f}
				</button>
			{/each}
		</div>
		{#if sources.length}
			<div class="seg" role="group" aria-label="Filter by source">
				{#each sources as s (s)}
					<button class="src" class:on={source === s} onclick={() => ((app.historySource[pid] = s), (active = 0))}>{s === 'all' ? 'All sources' : s}</button>
				{/each}
			</div>
		{/if}
		{#if shown[active]}
			{@const selected = shown[active]}
			<span class="muted keys">
				Enter opens
				{#if isImported(selected)}
					· imported run
					{#if selected.firstFailure && app.detail?.deferPath && app.dbtReady}
						· <a href={runHref(pid, selected.id)}>Reproduce locally in Failures</a>
					{/if}
				{:else if ['queued', 'running'].includes(selected.status)}
					· Right-click to cancel
				{:else if app.dbtReady}
					· <kbd>Shift</kbd> <kbd>R</kbd> reruns
				{/if}
			</span>
		{/if}
		<span class="right">
			<a class="btn" href={insightsHref(pid, source === 'all' ? undefined : source)} title="Slower, flaky, failing and most expensive nodes over 14 days">Insights</a>
			{#if locations.length}
				{#if lastSync && !warnings.length && !sourceError}<span class="muted num sync">last success {formatAge(lastSync, app.now)}</span>{/if}
				<button class="syncbtn" onclick={sync} disabled={syncing}>
					{#if syncing}<StatusGlyph status="running" size={11} />{/if}
					{syncing ? 'Syncing' : 'Sync'}
				</button>
			{/if}
			{#if loadedSourcesFor === pid}
				<LocationsPopover {pid} bind:open={sourcesOpen} bind:locations onadded={sync} />
			{/if}
		</span>
	</div>
	{#if warnings.length || sourceError}
		<div class="warning" role="status">
			<StatusGlyph status="warn" />
			<span>{sourceError || warnings.join(' · ')} · Showing saved runs</span>
			<button onclick={() => (sourcesOpen = true)}>Check sources</button>
		</div>
	{/if}
	<div class="scroll">
		<table class="grid runs">
			<thead>
				<tr><th></th><th class="rid">Run</th><th>Command</th><th>Target</th><th></th><th>Duration</th><th>Results</th><th>Started</th></tr>
			</thead>
			<tbody>
				{#each shown as r, i (r.id)}
					{@const delta = durationDelta(runs, r)}
					<tr class="click" use:runMenu={r} class:sel={i === active} onmouseenter={() => (active = i)}>
						<td class="g"><StatusGlyph status={r.status} /></td>
						<td class="num muted rid">#{r.id}</td>
						<!-- the command is the row's link; its ::after covers the row, so any click opens the run and Cmd-click opens a tab -->
						<td class="mono cmd"><a class="rowlink ellipsis" onfocus={() => (active = i)} href={runHref(pid, r.id)}>{r.command}</a></td>
						<td class="muted">{r.target ?? 'unknown'}</td>
						<td>
							{#if app.cancelling[r.id]}<span class="muted">Cancelling…</span>
							{:else if isImported(r)}<span class="chip prod" title="Imported from {r.source}{r.gitBranch ? `, ${r.gitBranch}` : ''}{r.gitSha ? ` at ${r.gitSha.slice(0, 7)}` : ''}">{r.source}</span>
							{:else if r.deferred}<span class="chip">defer</span>{/if}
						</td>
						<td class="num">
							{formatDuration(secondsBetween(r.startedAt, r.finishedAt, app.now))}
							{#if formatDelta(delta)}<span class="delta" class:slower={delta! > 0} title="Against the median of the last 10 runs of this command{isImported(r) ? ` from ${r.source}` : ''}">{formatDelta(delta)}</span>{/if}
						</td>
						<td class="num muted results">
							{formatCounts(r.counts)}{#if r.firstFailure}<span class="first"
									>, <a class="mono" href={runResultHref(pid, r.id, r.firstFailure.uniqueId)} title="Open {r.firstFailure.name} in this run"
										><StatusGlyph status="error" size={10} /> {r.firstFailure.name}</a
									></span
								>{/if}
						</td>
						<td class="num muted">{formatAge(r.startedAt, app.now)}</td>
					</tr>
				{:else}
					<tr class="none">
						<td colspan="8">
							{#if !loaded}
								<Skeleton rows={8} label="Loading runs" />
							{:else if loadError}
								<EmptyState title="Could not load the runs" hint={loadError} action={{ label: 'Retry', onclick: () => ((loaded = false), loadRuns(pid)) }} />
							{:else if filter === 'all' && source === 'all'}
								<EmptyState
									title="No runs yet"
									hint="Runs you start from the command bar show up here, with their timeline, results and log."
									shortcut={{ keys: `${isMac ? 'Cmd' : 'Ctrl'} E`, label: 'focuses the command bar' }}
									action={{ label: 'Add run source', onclick: () => (sourcesOpen = true) }}
								/>
							{:else}
								<EmptyState
									title="No runs for this filter"
									hint="No run matches this status and source."
									action={{ label: 'Show all runs', onclick: () => ((filter = 'all'), (app.historySource[pid] = 'all')) }}
								/>
							{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.warning {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 6px 16px;
		color: var(--warn);
		flex-wrap: wrap;
		border-bottom: 1px solid var(--border);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 16px;
		padding: 8px 16px;
		border-bottom: 1px solid var(--border);
	}
	.seg button {
		display: inline-flex;
		gap: 6px;
		align-items: center;
		text-transform: capitalize;
	}
	.seg button.src {
		text-transform: none;
	}
	.rid {
		text-align: right;
		width: 1%;
	}
	.right {
		margin-left: auto;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	a.btn {
		display: inline-flex;
		align-items: center;
		height: 24px;
		padding: 0 8px;
		border: 1px solid var(--border);
		border-radius: 4px;
		color: var(--text);
	}
	a.btn:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.sync,
	.keys {
		font-size: var(--fs-12);
		white-space: nowrap;
	}
	.bar {
		flex-wrap: wrap;
		row-gap: 8px;
	}
	.syncbtn {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.scroll {
		flex: 1;
		overflow: auto;
	}
	.runs td {
		height: var(--row);
		white-space: nowrap;
	}
	.runs td.g,
	.runs th:first-child {
		width: 28px;
		padding-left: 16px;
	}
	.cmd {
		max-width: 320px;
	}
	.runs tbody tr {
		position: relative;
	}
	.rowlink {
		display: block;
		color: var(--text);
	}
	.rowlink:hover {
		text-decoration: none;
	}
	.rowlink::after {
		content: '';
		position: absolute;
		inset: 0;
	}
	.first a {
		position: relative;
		z-index: 1;
		color: var(--text);
	}
	.delta {
		margin-left: 6px;
		font-size: var(--fs-12);
		color: var(--muted);
	}
	.runs tr.none td {
		height: auto;
		white-space: normal;
		padding: 0;
		border-bottom: none;
	}
	.delta.slower {
		color: var(--warn);
	}
	.first {
		color: var(--text);
	}
	.first :global(svg) {
		vertical-align: -1px;
	}
</style>
