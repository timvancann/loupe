<script lang="ts">
	// One line when column lineage is unavailable: why, and Refresh lineage (not on dbt-oss). When the last
	// refresh failed it also shows dbt's key error line and links to that run.
	import type { ColumnLineage } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { runHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { lineage, pid }: { lineage: ColumnLineage; pid: number } = $props();
</script>

<div class="notice line">
	<div class="reason">
		<span>{lineage.reason ?? 'Column lineage needs full dbt.'}</span>
		{#if lineage.error}
			<span class="err"><StatusGlyph status="error" size={10} /> <code class="mono">{lineage.error}</code></span>
		{/if}
	</div>
	{#if lineage.failedRun != null}<a href={runHref(pid, lineage.failedRun)}>View run</a>{/if}
	<!-- dbt-oss writes no column lineage, so refreshing cannot help until full dbt is installed -->
	{#if app.projects.find((p) => p.id === pid)?.dbt.flavour !== 'oss'}
		<button onclick={() => app.refreshLineage()} disabled={app.runActive}>Refresh lineage</button>
	{/if}
</div>

<style>
	.line {
		padding: 4px 16px;
		border-bottom: 1px solid var(--border);
	}
	.reason {
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding: 2px 0;
	}
	.err {
		color: var(--text);
		display: flex;
		align-items: baseline;
		gap: 6px;
	}
	a {
		flex: none;
		font-size: var(--fs-12);
	}
</style>
