<script lang="ts">
	// Top-bar run indicator: "build 37/212 1:42" while running, the result for 10 s after, then
	// "last run 2m ago". Only the glyph and the error count carry colour.
	import { runMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { progress } from '#lib/runState.ts';
	import { commandVerb } from '#lib/status.ts';
	import { formatAge, formatDuration, secondsBetween } from '#lib/format.ts';
	import { runHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	const showing = $derived(app.showingRun);
	const prog = $derived(showing ? progress(showing) : null);
	const last = $derived(
		app.projectId != null ? (app.lastFinished[app.projectId] ?? app.detail?.project.latestRun ?? null) : null
	);
	const elapsed = $derived(
		showing ? secondsBetween(showing.summary.startedAt, showing.summary.finishedAt, app.now) : null
	);
	const glyph = $derived(showing ? (showing.finished ? showing.summary.status : showing.summary.status === 'queued' ? 'queued' : 'running') : last?.status);
</script>

{#if app.projectId != null && (showing || last)}
	{@const run = showing?.summary ?? last!}
	<div class="pill" use:runMenu={run} class:live={showing && !showing.finished}>
		<a href={runHref(app.projectId, run.id)} class="body">
			<StatusGlyph status={glyph} />
			{#if showing && prog}
				<span class="mono verb">{commandVerb(run.command)}</span>
				{#if run.status === 'queued'}
					<span class="muted">queued</span>
				{:else}
					<span class="num">{prog.done}{prog.total != null ? `/${prog.total}` : ''}</span>
					{#if prog.errors}<span class="num err">{prog.errors} err</span>{/if}
					<span class="num muted">{formatDuration(elapsed)}</span>
				{/if}
			{:else if last}
				<span class="muted">last run {formatAge(last.finishedAt ?? last.startedAt, app.now)}</span>
			{/if}
		</a>
		{#if showing && !showing.finished}
			<button class="cancel" disabled={app.cancelling[run.id]} onclick={() => app.cancel()} title="Cancel run (Cmd+.)">{app.cancelling[run.id] ? 'Cancelling…' : 'Cancel'}</button>
		{/if}
	</div>
{/if}

<style>
	.pill {
		position: relative;
		flex: none;
		display: flex;
		align-items: center;
		height: 26px;
		border: 1px solid var(--border);
		border-radius: 13px;
		background: var(--bg);
		max-width: 260px;
	}
	.body {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 0 10px;
		color: var(--text);
		white-space: nowrap;
		height: 100%;
	}
	.body:hover {
		text-decoration: none;
	}
	.err {
		color: var(--err);
	}
	.cancel {
		display: none;
		height: 20px;
		padding: 0 8px;
		margin-right: 3px;
		border-radius: 10px;
		font-size: var(--fs-12);
	}
	.pill.live:hover .cancel,
	.cancel:focus-visible {
		display: block;
	}
</style>
