<script lang="ts">
	// The parsed run log (ruling 13): filter by level and node, search, one line per dbt event.
	// Level is a word and a glyph, never colour alone.
	import type { LogLine } from '#lib/api.ts';
	import { filterLog, levelCounts, logTime, splitHits, type LevelFilter } from '#lib/runLog.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';

	let {
		lines,
		names,
		node = null,
		onnode
	}: {
		lines: LogLine[];
		/** node names by unique id, for the node filter */
		names: Map<string, string>;
		/** the node the log is scoped to (in the URL) */
		node?: string | null;
		onnode: (uniqueId: string | null) => void;
	} = $props();

	let level = $state<LevelFilter>('all');
	let query = $state('');
	let scroller: HTMLElement | undefined = $state();
	let follow = $state(true);

	const counts = $derived(levelCounts(lines));
	const shown = $derived(filterLog(lines, { level, node, query }));
	const nodes = $derived([...new Set(lines.map((l) => l.uniqueId).filter((x): x is string => !!x))].sort((a, b) => (names.get(a) ?? a).localeCompare(names.get(b) ?? b)));
	const nameOf = (id: string) => names.get(id) ?? id.split('.').slice(2).join('.');
	const glyph = (l: LogLine['level']) => (l === 'error' ? 'error' : l === 'warn' ? 'warn' : null);

	// keep the newest line in view while following a live log
	$effect(() => {
		void shown.length;
		if (follow && scroller) scroller.scrollTop = scroller.scrollHeight;
	});
	function onscroll() {
		if (!scroller) return;
		follow = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 24;
	}
</script>

<div class="lv">
	<div class="bar">
		<div class="seg" role="group" aria-label="Level">
			<button class:on={level === 'all'} onclick={() => (level = 'all')}>All <span class="num muted">{lines.length}</span></button>
			<button class:on={level === 'warn'} onclick={() => (level = 'warn')}
				><StatusGlyph status="warn" size={10} /> Warnings <span class="num muted">{counts.warn}</span></button
			>
			<button class:on={level === 'error'} onclick={() => (level = 'error')}><StatusGlyph status="error" size={10} /> Errors <span class="num muted">{counts.error}</span></button>
		</div>
		<select aria-label="Node" value={node ?? ''} onchange={(e) => onnode(e.currentTarget.value || null)}>
			<option value="">All nodes</option>
			{#if node && !nodes.includes(node)}<option value={node}>{nameOf(node)}</option>{/if}
			{#each nodes as id (id)}<option value={id}>{nameOf(id)}</option>{/each}
		</select>
		<input type="search" placeholder="Search the log" aria-label="Search the log" bind:value={query} />
		<span class="muted num">{shown.length} of {lines.length}</span>
		{#if node || level !== 'all' || query}
			<button class="ghost" onclick={() => ((level = 'all'), (query = ''), onnode(null))}>Show all lines</button>
		{/if}
	</div>
	{#if shown.length}
		<div class="lines mono" bind:this={scroller} {onscroll} role="log">
			{#each shown as l, i (i)}
				<div class="ln" data-level={l.level}>
					<span class="t muted num">{logTime(l.ts)}</span>
					<span class="lvl">{#if glyph(l.level)}<StatusGlyph status={glyph(l.level)} size={10} />{/if}{l.level}</span>
					<span class="code muted" title={l.event ?? ''}>{l.code ?? ''}</span>
					<span class="m">{#each splitHits(l.message, query) as part, j (j)}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
					{#if l.uniqueId && !node}
						<button class="ghost nd" onclick={() => onnode(l.uniqueId)} title="Only lines about {nameOf(l.uniqueId)}">{nameOf(l.uniqueId)}</button>
					{/if}
				</div>
			{/each}
		</div>
	{:else}
		<EmptyState
			title={node ? `No lines about ${nameOf(node)}` : 'No lines match'}
			hint={lines.length ? 'Try another level, node or search.' : 'dbt wrote no output for this run.'}
		/>
	{/if}
</div>

<style>
	.lv {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
		padding: 8px 16px;
	}
	.seg button {
		display: inline-flex;
		align-items: center;
		gap: 5px;
	}
	select {
		max-width: 220px;
	}
	input[type='search'] {
		width: 220px;
	}
	.lines {
		flex: 1;
		overflow: auto;
		padding: 4px 16px 12px;
		font-size: var(--fs-12);
	}
	.ln {
		display: grid;
		grid-template-columns: 64px 56px 44px minmax(0, 1fr) auto;
		gap: 8px;
		align-items: baseline;
		padding: 1px 0;
	}
	.ln + .ln {
		border-top: 1px solid var(--border-subtle);
	}
	.lvl {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.ln[data-level='error'] .lvl,
	.ln[data-level='error'] .m {
		color: var(--err);
	}
	.ln[data-level='warn'] .lvl,
	.ln[data-level='warn'] .m {
		color: var(--warn);
	}
	.m {
		white-space: pre-wrap;
		word-break: break-word;
	}
	mark {
		background: color-mix(in srgb, var(--accent) 30%, transparent);
		color: inherit;
		border-radius: 2px;
		box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 50%, transparent);
	}
	.nd {
		height: 18px;
		padding: 0 4px;
		font-weight: 400;
		color: var(--muted);
		font-family: var(--font-mono);
		font-size: var(--fs-11);
		max-width: 200px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
