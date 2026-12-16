<script lang="ts">
	// A source's freshness: one check's result (status, max_loaded_at and the limits it used, all
	// from the same check), from local when the header shows a local result (so they agree), else
	// prod, with a switch between them.
	// The YAML limits show beside the check's only when they differ. Check freshness runs it now;
	// app.version moves when that run ends, which reloads the history.
	import { api, type FreshnessHistory, type NodeDetail } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge, formatSpan } from '#lib/format.ts';
	import { sourceFreshnessView } from '#lib/sourceFreshness.ts';
	import { statusKind } from '#lib/status.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	let { node, pid }: { node: NodeDetail; pid: number } = $props();
	const src = $derived(node.source!);

	let hist = $state.raw<FreshnessHistory | null>(null);
	// a failed read must not look like "never checked"
	let histError = $state<string | null>(null);
	let picked = $state<string | null>(null);
	// until the first answer nothing is known: no "never checked" while it loads
	let loaded = $state(false);
	$effect(() => {
		void app.version;
		const p = pid;
		api.getFreshnessHistory(p).then(
			(h) => p === pid && ((hist = h), (histError = null), (loaded = true)),
			(e) => p === pid && ((hist = null), (histError = String(e)), (loaded = true))
		);
	});
	// the header shows the latest local result, so the block starts on local when there is one
	const view = $derived(sourceFreshnessView(hist, node.uniqueId, picked, node.latest ? 'local' : null));
	const point = $derived(view.point);
	// the limits the shown check used; the YAML ones until there is a check
	const warnAfter = $derived(view.series ? view.series.warnAfter : src.warnAfter);
	const errorAfter = $derived(view.series ? view.series.errorAfter : src.errorAfter);

	// only while it runs: a finished check's result is in the history, which reloads when it ends
	const live = $derived(statusKind(app.liveStatus(node.uniqueId)) === 'running' ? app.liveStatus(node.uniqueId) : null);
	const configured = $derived(src.warnAfter != null || src.errorAfter != null);
	/** dbt's words for a freshness result; warn and error mean the data is stale */
	const glyph = (s: string) => (s === 'warn' || s === 'error' ? 'stale' : s);
	const word = (s: string) =>
		s === 'pass' ? 'fresh' : s === 'warn' ? 'stale, past the warn limit' : s === 'error' ? 'stale, past the error limit' : s === 'runtime error' ? 'check failed' : s;
	/** source:<source_name>.<table>, from source.<package>.<source_name>.<table> */
	const selector = $derived(`source:${node.uniqueId.split('.').slice(2).join('.')}`);
</script>

{#snippet limit(used: number | null, yaml: number | null)}
	{#if used != null}{formatSpan(used)}{:else}<span class="muted">not set</span>{/if}
	{#if view.series && yaml !== used}<span class="muted">(configured {yaml != null ? formatSpan(yaml) : 'not set'})</span>{/if}
{/snippet}

<h2>Freshness</h2>
<dl>
	<dt>loaded_at_field</dt>
	<dd>{#if src.loadedAtField}<span class="mono">{src.loadedAtField}</span>{:else}<span class="muted">not set</span>{/if}</dd>
</dl>
{#if !loaded}
	<Skeleton rows={5} label="Loading freshness" />
{:else}
<dl>
	{#if view.envs.length > 1}
		<dt>result from</dt>
		<dd>
			<div class="seg" role="group" aria-label="Freshness result from">
				{#each view.envs as e (e)}<button class:on={view.env === e} onclick={() => (picked = e)}>{e}</button>{/each}
			</div>
		</dd>
	{:else if view.env}
		<dt>result from</dt>
		<dd>{view.env}</dd>
	{/if}
	<dt>status</dt>
	<dd>
		{#if live}
			<StatusGlyph status={live} /> checking now
		{:else if point}
			<StatusGlyph status={glyph(point.status)} />
			<span class:err={point.status === 'error' || point.status === 'runtime error'} class:warn={point.status === 'warn'}>{word(point.status)}</span>
		{:else if histError}
			<StatusGlyph status="error" size={10} /> <span class="err">freshness history unavailable: {histError}</span>
		{:else}
			<StatusGlyph status="never" /> <span class="muted">never checked</span>
		{/if}
	</dd>
	<dt>max_loaded_at</dt>
	<dd class="num">
		{#if point?.maxLoadedAt}<span title={point.maxLoadedAt}>{formatAge(point.maxLoadedAt, app.now)}</span>{:else}<span class="muted">{point ? 'not reported' : 'not checked'}</span>{/if}
	</dd>
	<dt>warn after</dt>
	<dd class="num">{@render limit(warnAfter, src.warnAfter)}</dd>
	<dt>error after</dt>
	<dd class="num">{@render limit(errorAfter, src.errorAfter)}</dd>
	<dt>last check</dt>
	<dd class="num">{#if point}{formatAge(point.checkedAt, app.now)}{:else}<span class="muted">never</span>{/if}</dd>
	<dt>downstream</dt>
	<dd class="num">{src.downstreamModels} {src.downstreamModels === 1 ? 'model' : 'models'}</dd>
</dl>
{/if}
<div class="actions">
	<!-- the check runs locally, so its result shows under local -->
	<button onclick={() => ((picked = 'local'), app.run(`source freshness --select ${selector}`))} disabled={!!live} title="Runs dbt source freshness --select {selector} locally">Check freshness</button>
	{#if !configured && !src.loadedAtField}<span class="muted hint">No freshness config: dbt skips this source.</span>{/if}
</div>

<style>
	h2 {
		margin-bottom: 6px;
	}
	dl {
		display: grid;
		/* fixed first column: the field and the result are two lists that must line up */
		grid-template-columns: 112px 1fr;
		gap: 2px 16px;
		margin: 0 0 2px;
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.err {
		color: var(--err);
	}
	.warn {
		color: var(--warn);
	}
	.actions {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 20px;
	}
	.hint {
		font-size: var(--fs-12);
	}
</style>
