<script lang="ts">
	import { onMount } from 'svelte';
	import { diffLines } from 'diff';
	import { api } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatTime } from '#lib/format.ts';
	import { runResultHref } from '#lib/paths.ts';

	let { node, projectId }: { node: { name: string; uniqueId: string }; projectId: number } = $props();
	let dialog: HTMLDialogElement;
	const comparison = $derived(api.buildStatus(projectId, node.uniqueId).then(rows => rows[node.uniqueId]));
	onMount(() => dialog.showModal());
</script>

<dialog bind:this={dialog} onclose={() => app.comparing = null} onkeydown={e => e.stopPropagation()} aria-labelledby="compare-title">
	<header>
		<h2 id="compare-title">{node.name} · Last successful build</h2>
		<button class="small" onclick={() => dialog.close()}>Close</button>
	</header>
	{#await comparison}
		<p>Loading saved definition…</p>
	{:then build}
		{#if !build}
			<p>No comparable definition is available for this object and target.</p>
		{:else if build.state === 'never'}
			<p>No successful local build recorded for this object on this target.</p>
		{:else}
			<p>
				<a href={runResultHref(projectId, build.runId!, node.uniqueId)} onclick={() => dialog.close()}>Run #{build.runId}</a>
				· {app.detail?.target ?? app.detail?.defaultTarget} · {formatTime(build.at)}
				{#if build.failed} · Latest build failed{/if}
			</p>
			{#if build.state === 'unavailable'}
				<p>Cannot verify both definitions. Check the current parse and the saved run snapshot.</p>
			{:else if build.state === 'current'}
				<p>The model and its dependencies match this build.</p>
			{:else if build.state === 'upstream'}
				<p>This definition is unchanged. An upstream dependency changed since the build.</p>
			{:else}
				{#if build.columns.length}
					<h3>Declared columns</h3>
					<ul>
						{#each build.columns as column}
							<li><code>{column.name}</code> {column.kind === 'retyped' ? `${column.before} → ${column.after}` : column.kind}</li>
						{/each}
					</ul>
				{/if}
				{#if build.before != null && build.after != null && build.before !== build.after}
					{@const parts = diffLines(build.before, build.after, { timeout: 100 })}
					<h3>Source SQL · − built / + current</h3>
					{#if parts}
						<pre class="mono">{#each parts as part}<span class:add={part.added} class:del={part.removed}>{(part.value.endsWith('\n') ? part.value : part.value + '\n').replace(/^(.+)$/gm, (part.added ? '+ ' : part.removed ? '- ' : '  ') + '$1')}</span>{/each}</pre>
					{:else}
						<p>The SQL is too large for an inline comparison.</p>
					{/if}
				{:else if !build.columns.length}
					<p>The definition changed outside the source SQL or declared column names and types.</p>
				{/if}
			{/if}
		{/if}
	{:catch error}
		<p>Could not compare definitions. {String(error)}</p>
	{/await}
</dialog>

<style>
	dialog { padding: 20px; width: min(810px, 94vw); max-height: 85vh; border-radius: 12px; color: var(--text); background: var(--surface); border: 1px solid var(--border); }
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
	h2 { font-size: 16px; margin: 0; overflow-wrap: anywhere; }
	h3 { font-size: 13px; margin: 16px 0 6px; }
	ul { margin: 0; padding-left: 20px; }
	pre { white-space: pre; overflow: auto; max-height: 50vh; margin: 0; padding: 12px; background: var(--bg); line-height: 1.6; user-select: text; }
	.add { background: color-mix(in srgb, var(--ok) 18%, var(--bg)); }
	.del { background: color-mix(in srgb, var(--err) 18%, var(--bg)); }
</style>
