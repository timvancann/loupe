<script lang="ts">
	// Source and compiled SQL, read-only. s / c switch (handled by the page). Compiled code is
	// marked stale when the source file changed after the last compile.
	import type { NodeDetail } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge } from '#lib/format.ts';
	import { goto } from '$app/navigation';
	import { sqlHref } from '#lib/paths.ts';
	import { selectAllFrom } from '#lib/sqlComplete.ts';
	import CodeView from '#lib/components/common/CodeView.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { node, view = $bindable('source') }: { node: NodeDetail; view: 'source' | 'compiled' } = $props();

	const code = $derived(view === 'source' ? node.rawCode : node.compiledCode);
	const sel = $derived(node.resourceType === 'source' ? `source:${node.name}` : node.name);
</script>

<div class="tab">
	<div class="bar">
		<div class="seg">
			<button class:on={view === 'source'} onclick={() => (view = 'source')}>Source <kbd>s</kbd></button>
			<button class:on={view === 'compiled'} onclick={() => (view = 'compiled')}>Compiled <kbd>c</kbd></button>
		</div>
		{#if view === 'compiled'}
			{#if node.compiledAt}<span class="muted">compiled {formatAge(node.compiledAt, app.now)}</span>{/if}
			{#if node.compiledStale}
				<span class="stale"><StatusGlyph status="stale" /> stale, the source changed after this compile</span>
			{/if}
			<button onclick={() => app.run(`compile -s ${sel}`)}>Compile</button>
		{/if}
		{#if app.projectId != null && ['model', 'seed', 'snapshot', 'source'].includes(node.resourceType)}
			{@const pid = app.projectId}
			<button class="sqlbtn" onclick={() => goto(sqlHref(pid, selectAllFrom(node), node.name))} title={selectAllFrom(node)}>Open in SQL</button>
		{/if}
	</div>
	<div class="body">
		{#if code}
			<!-- ref(), source() and macro calls link only in the source (ruling 17) -->
			<CodeView {code} links={view === 'source'} />
		{:else}
			<div class="empty">
				{view === 'compiled' ? 'Not compiled yet. Compile to see the SQL dbt sends.' : 'No source code for this resource.'}
			</div>
		{/if}
	</div>
</div>

<style>
	.tab {
		display: flex;
		flex-direction: column;
		min-height: 0;
		flex: 1;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 16px;
		border-bottom: 1px solid var(--border);
	}
	.sqlbtn {
		margin-left: auto;
	}
	.seg kbd {
		margin-left: 4px;
	}
	.stale {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--warn);
	}
	.body {
		flex: 1;
		min-height: 0;
		background: var(--surface);
	}
</style>
