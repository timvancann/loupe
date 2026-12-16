<script lang="ts">
	// Source freshness. With no source configured: why Run is off, a YAML snippet to start from
	// and the sources with the most downstream models. Otherwise the rows, closest to their error
	// limit first (the backend's order).
	// With stored history (Wave 6): a source switch, prod first when a location has imported
	// sources.json, and per table a strip of its loaded-at age over the stored checks.
	import type { FreshnessHistory, FreshnessSeries, HealthState } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { formatAge } from '#lib/format.ts';
	import { FRESHNESS_SNIPPET, formatLimit, formatSecs, freshnessLimits } from '#lib/health.ts';
	import { nodeGlyph } from '#lib/status.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import FreshnessStrip from '#lib/components/health/FreshnessStrip.svelte';

	/** A late source is stale, as the tree and the source header say: the clock, "stale (error)". */
	const glyph = (s: string) => nodeGlyph(s, 'source');
	const label = (s: string) => (s === 'warn' || s === 'error' ? `stale (${s})` : s);

	let {
		health,
		pid,
		history = null,
		picked = $bindable(null)
	}: {
		health: HealthState;
		pid: number;
		history?: FreshnessHistory | null;
		/** the source picked in the switch; null shows the default (prod when there is one) */
		picked?: string | null;
	} = $props();
	const result = $derived(health.freshness);

	const sources = $derived(history?.sources ?? []);
	const source = $derived(picked && sources.includes(picked) ? picked : (history?.defaultSource ?? 'local'));
	const seriesOf = $derived(new Map((history?.tables ?? []).filter((t) => t.source === source).map((t) => [t.uniqueId, t])));
	/** the shown source's stored tables, worst latest status first */
	const importedRows = $derived(
		[...seriesOf.values()]
			.filter((t) => t.points.length)
			.sort((a, b) => rank(b) - rank(a) || a.name.localeCompare(b.name))
	);
	function rank(t: FreshnessSeries): number {
		const s = t.points.at(-1)!.status;
		return s === 'error' || s === 'runtime error' ? 2 : s === 'warn' ? 1 : 0;
	}
	function limits(t: FreshnessSeries): string {
		const p = t.points.at(-1)!;
		const parts: string[] = [];
		if (p.ageSecs != null) parts.push(`${formatSecs(p.ageSecs)} old`);
		if (t.warnAfter != null) parts.push(`warn after ${formatLimit(t.warnAfter)}`);
		if (t.errorAfter != null) parts.push(`error after ${formatLimit(t.errorAfter)}`);
		return parts.join(', ');
	}

	async function copySnippet() {
		try {
			await navigator.clipboard.writeText(FRESHNESS_SNIPPET);
			app.notify('Copied the freshness snippet');
		} catch {
			app.notify(FRESHNESS_SNIPPET);
		}
	}
</script>

{#if sources.length > 1}
	<div class="src">
		<span class="muted">History from</span>
		<div class="seg" role="group" aria-label="History from">
			{#each sources as s (s)}
				<button class:on={source === s} onclick={() => (picked = s)}>{s}</button>
			{/each}
		</div>
		{#if source !== 'local'}<span class="muted">From the sources.json files synced from {source}</span>{/if}
	</div>
{/if}
{#if source !== 'local' || (!result && importedRows.length)}
	{#if importedRows.length}
		<table class="grid">
			<tbody>
				{#each importedRows as t (t.uniqueId)}
					{@const p = t.points.at(-1)!}
					<tr>
						<td class="g"><StatusGlyph status={glyph(p.status)} /></td>
						<td><span class="name"><TypeGlyph type="source" /> <a href={nodeHref(pid, t.uniqueId)}>{t.name}</a></span></td>
						<td class="st">{label(p.status)}</td>
						<td class="num muted">{limits(t)}</td>
						<td class="num muted">checked {formatAge(p.checkedAt, app.now)}</td>
						<td class="strip"><FreshnessStrip series={t} /></td>
					</tr>
				{/each}
			</tbody>
		</table>
	{:else}
		<p class="muted">No freshness results from {source} yet.</p>
	{/if}
{:else if health.freshnessConfigured === 0}
	<p>No source has a freshness config, so running would check nothing.</p>
	<p class="muted">Add <span class="mono">loaded_at_field</span> and <span class="mono">freshness</span> to a source's YAML, for example:</p>
	<div class="snippet">
		<pre class="mono">{FRESHNESS_SNIPPET}</pre>
		<button class="copy" onclick={copySnippet}>Copy</button>
	</div>
	{#if health.topSources.length}
		<p class="muted">Where to start: the sources with the most downstream models.</p>
		<table class="grid">
			<tbody>
				{#each health.topSources as s (s.uniqueId)}
					<tr>
						<td><span class="name"><TypeGlyph type="source" /> <a href={nodeHref(pid, s.uniqueId)}>{s.name}</a></span></td>
						<td class="num muted right">{s.downstream} downstream {s.downstream === 1 ? 'model' : 'models'}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
{:else if result}
	<table class="grid">
		<tbody>
			{#each result.payload.rows as r (r.uniqueId)}
				<tr>
					<td class="g"><StatusGlyph status={glyph(r.status)} /></td>
					<td><span class="name"><TypeGlyph type="source" /> <a href={nodeHref(pid, r.uniqueId)}>{r.name}</a></span></td>
					<td class="st">{label(r.status)}</td>
					<td class="num muted">{r.message ?? freshnessLimits(r)}</td>
					{#if seriesOf.size}<td class="strip">{#if seriesOf.get(r.uniqueId)}<FreshnessStrip series={seriesOf.get(r.uniqueId)!} />{/if}</td>{/if}
				</tr>
			{/each}
		</tbody>
	</table>
	{#if result.payload.unconfigured}
		<p class="muted num">{result.payload.unconfigured} {result.payload.unconfigured === 1 ? 'source has' : 'sources have'} no freshness config and {result.payload.unconfigured === 1 ? 'was' : 'were'} not checked.</p>
	{/if}
{:else}
	<p class="muted num">{health.freshnessConfigured} of {health.sourceCount} sources have a freshness config. Not run yet.</p>
{/if}

<style>
	p {
		margin: 4px 0;
	}
	.snippet {
		position: relative;
		margin: 8px 0 12px;
	}
	pre {
		margin: 0;
		padding: 8px 12px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		overflow: auto;
	}
	.copy {
		position: absolute;
		top: 6px;
		right: 6px;
	}
	.name {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	td.g {
		width: 20px;
	}
	.st {
		white-space: nowrap;
	}
	.right {
		text-align: right;
	}
	.src {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 8px;
	}
	td.strip {
		width: 190px;
		padding-top: 2px;
		padding-bottom: 2px;
	}
</style>
