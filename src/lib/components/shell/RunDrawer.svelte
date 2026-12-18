<script lang="ts">
	// Cmd+J, the Live drawer: the run going on now, its nodes and log tail. When nothing runs, the
	// last run's nodes and log, so the drawer still answers "what just happened"; the Runs tab
	// holds the full history. 280px above the command bar.
	import { api, type RunDetail } from '#lib/api.ts';
	import { runMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatCounts } from '#lib/status.ts';
	import { formatAge } from '#lib/format.ts';
	import { nodeHref, runHref, runsHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let last = $state.raw<RunDetail | null>(null);
	let logEl: HTMLElement | undefined = $state();

	const live = $derived(app.liveRun);

	// idle: the newest run, fetched again whenever runs change
	$effect(() => {
		const pid = app.projectId;
		void app.version;
		if (pid == null || live) return;
		api.listRuns(pid).then(
			(runs) => (runs[0] ? api.getRun(runs[0].id).then((d) => (last = d)) : (last = null)),
			(e) => app.error(e)
		);
	});

	/** The run on show: the live one, or else the last one. */
	const shown = $derived(
		live
			? { runId: live.runId, command: live.summary.command, counts: live.summary.counts, startedAt: null, nodes: Object.entries(live.nodes), log: live.log }
			: last
				? {
						runId: last.summary.id,
						command: last.summary.command,
						counts: last.summary.counts,
						startedAt: last.summary.startedAt,
						nodes: last.results.map((r): [string, string] => [r.uniqueId, r.status]),
						log: last.log
					}
				: null
	);
	const names = $derived(new Map(app.tree.map((t) => [t.uniqueId, t.name])));
	const order: Record<string, number> = { running: 0, error: 1, fail: 1, warn: 2, skipped: 3 };
	const nodes = $derived(
		(shown?.nodes ?? [])
			.map(([id, status]) => ({ id, status, name: names.get(id) ?? id.split('.').pop()! }))
			.sort((a, b) => (order[a.status] ?? 4) - (order[b.status] ?? 4) || a.name.localeCompare(b.name))
	);

	$effect(() => {
		void shown?.log.length;
		if (logEl) logEl.scrollTop = logEl.scrollHeight;
	});

	// Esc closes the drawer while focus is in it, or right after it opened (until focus or a click
	// goes somewhere else), so Cmd+J then Esc undoes itself.
	let el: HTMLElement | undefined = $state();
	let fresh = true;
	const away = (e: Event) => {
		if (el && !el.contains(e.target as Node)) fresh = false;
	};
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== 'Escape' || e.defaultPrevented) return;
		if (fresh || (el && el.contains(document.activeElement))) {
			e.preventDefault();
			app.drawerOpen = false;
		}
	}
</script>

<svelte:window {onkeydown} onfocusin={away} onpointerdown={away} />

<section class="drawer" aria-label="Live" bind:this={el}>
	<div class="col">
		<div class="h" use:runMenu={live?.summary ?? null}>
			<h2>
				{#if live && !live.finished}Live{:else if shown}Last run{:else}Live{/if}
				{#if shown && app.projectId != null}
					<a class="muted run num" href={runHref(app.projectId, shown.runId)} title="dbt {shown.command}">#{shown.runId} <span class="mono">dbt {shown.command}</span></a>
				{/if}
			</h2>
			{#if shown}<span class="muted num counts">{formatCounts(shown.counts)}{shown.startedAt ? `, ${formatAge(shown.startedAt, app.now)}` : ''}</span>{/if}
			{#if app.projectId != null}<a class="all" href={runsHref(app.projectId)}>All runs</a>{/if}
		</div>
		<div class="scroll">
			{#each nodes as n (n.id)}
				<a class="row" href={app.projectId != null ? nodeHref(app.projectId, n.id) : undefined}>
					<StatusGlyph status={n.status} />
					<span class="ellipsis">{n.name}</span>
					<span class="muted age">{n.status}</span>
				</a>
			{:else}
				<div class="empty">{shown ? 'No nodes in this run' : 'Start a run to see its nodes here'}</div>
			{/each}
		</div>
	</div>
	<div class="col log">
		<div class="h"><h2>Log</h2></div>
		<pre class="mono scroll" bind:this={logEl}>{shown?.log.join('\n') ?? ''}</pre>
	</div>
</section>

<style>
	.drawer {
		height: 280px;
		flex: none;
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
		border-top: 1px solid var(--border);
		background: var(--surface);
	}
	.col {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
		border-right: 1px solid var(--border);
	}
	.col:last-child {
		border-right: none;
	}
	.h {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 32px;
		padding: 0 12px;
		flex: none;
	}
	.h h2 {
		font-size: var(--fs-13);
		white-space: nowrap;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.run {
		font-weight: 400;
		margin-left: 6px;
	}
	.counts {
		font-size: var(--fs-12);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.all {
		margin-left: auto;
		flex: none;
	}
	.scroll {
		flex: 1;
		overflow: auto;
		padding: 0 4px 8px;
		margin: 0;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--row);
		padding: 0 8px;
		border-radius: var(--radius);
		color: var(--text);
	}
	.row:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.age {
		margin-left: auto;
		flex: none;
		font-size: var(--fs-12);
	}
	pre {
		padding: 0 12px 8px !important;
		white-space: pre-wrap;
		word-break: break-all;
		color: var(--muted);
	}
</style>
