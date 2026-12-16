<script lang="ts">
	// Diagnostics: log warnings and errors of the last 14 days, local and imported logs, grouped
	// by dbt event code. Errors first, then the most frequent. A group opens to its whole message
	// and the nodes it touched.
	import type { Diagnostics } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge } from '#lib/format.ts';
	import { nodeHref, runHref } from '#lib/paths.ts';
	import { SvelteSet } from 'svelte/reactivity';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	let { diagnostics, pid, error = null }: { diagnostics: Diagnostics | null; pid: number; error?: string | null } = $props();
	const open = new SvelteSet<string>();
	const key = (g: { code: string; level: string }) => `${g.level}:${g.code}`;
	const firstLine = (s: string) => s.split('\n')[0];
</script>

{#if error}
	<p class="muted">Could not load Diagnostics: {error}</p>
{:else if !diagnostics}
	<Skeleton rows={4} label="Loading Diagnostics" />
{:else if !diagnostics.groups.length}
	<p class="muted">No warnings or errors in run logs of the last 14 days.</p>
{:else}
	<!-- fixed layout: Message takes what is left and truncates, so From and Last stay on screen -->
	<table class="grid diag">
		<colgroup>
			<col style="width: 24px" />
			<col style="width: 104px" />
			<col />
			<col style="width: 56px" />
			<col style="width: 22%" />
			<col style="width: 92px" />
			<col style="width: 104px" />
		</colgroup>
		<thead>
			<tr>
				<th></th>
				<th>Code</th>
				<th>Message</th>
				<th class="right">Count</th>
				<th>Nodes</th>
				<th>From</th>
				<th>Last</th>
			</tr>
		</thead>
		<tbody>
			{#each diagnostics.groups as g (key(g))}
				{@const isOpen = open.has(key(g))}
				<tr class="click" onclick={() => (isOpen ? open.delete(key(g)) : open.add(key(g)))} aria-expanded={isOpen}>
					<td class="g"><StatusGlyph status={g.level} /></td>
					<td class="mono nowrap" title={g.event ?? ''}>{g.code || 'no code'}<span class="muted lvl">{g.level}</span></td>
					<td class="msg">
						{#if g.event}<span class="muted ev">{g.event}</span>{/if}
						{#if isOpen}<pre class="mono">{g.sample}</pre>{:else}<span class="ellipsis one">{firstLine(g.sample)}</span>{/if}
					</td>
					<td class="num right">{g.count}</td>
					<td><div class="nodes">
						{#if g.nodeCount}
							{#each isOpen ? g.nodes : g.nodes.slice(0, 2) as n (n.uniqueId)}
								<a class="mono" href={nodeHref(pid, n.uniqueId)} onclick={(e) => e.stopPropagation()}>{n.name}</a>
							{/each}
							{#if g.nodeCount > (isOpen ? g.nodes.length : 2)}<span class="muted num">and {g.nodeCount - (isOpen ? g.nodes.length : 2)} more</span>{/if}
						{:else}
							<span class="muted">project</span>
						{/if}
					</div></td>
					<td class="nowrap">{g.sources.join(', ')}</td>
					<td class="nowrap">
						{#if g.lastRunId != null}<a href={runHref(pid, g.lastRunId)} onclick={(e) => e.stopPropagation()}>#{g.lastRunId}</a>{/if}
						{#if g.lastAt}<span class="muted num">{formatAge(g.lastAt, app.now)}</span>{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
{/if}

<style>
	p {
		margin: 4px 0;
	}
	td {
		vertical-align: top;
	}
	td.g {
		width: 20px;
	}
	.nowrap {
		white-space: nowrap;
	}
	.lvl {
		margin-left: 6px;
		font-family: var(--font-ui);
		font-size: var(--fs-12);
	}
	.diag {
		table-layout: fixed;
		width: 100%;
	}
	.msg {
		min-width: 0;
		overflow: hidden;
	}
	.ev {
		display: block;
		font-size: var(--fs-12);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.one {
		display: block;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.nowrap {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	pre {
		margin: 2px 0 4px;
		white-space: pre-wrap;
		word-break: break-word;
		font-size: var(--fs-12);
	}
	.nodes {
		display: flex;
		flex-wrap: wrap;
		gap: 2px 8px;
		min-width: 0;
		overflow: hidden;
	}
	.right {
		text-align: right;
	}
</style>
