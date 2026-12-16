<script lang="ts">
	// Run timeline. Bars are packed into lanes by overlap (rows = peak concurrency), or one row per
	// node by start time. Only errors, warnings and running nodes get colour; the rest are grey.
	// Status also reads without colour: failed bars are hatched and warned bars striped at any
	// width, with a StatusGlyph where it fits, and the legend shows the same. The critical path is full
	// strength with a thicker stroke. While the run goes, running bars grow to "now" and a cursor
	// marks it. Clicking a bar opens a side panel with the node, its timings and actions.
	import type { NodeCost, NodeResult } from '#lib/api.ts';
	import { buildTimeline, fitLabel, ticks, type Bar } from '#lib/timeline.ts';
	import { formatDuration, formatTime } from '#lib/format.ts';
	import { statusKind } from '#lib/status.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { formatBytes, formatCount } from '#lib/insights.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import QueryId from '#lib/components/runs/QueryId.svelte';

	let {
		results,
		criticalPath,
		deltas,
		pid,
		costs = {},
		now = null,
		selected = null,
		onpick,
		onlog = null,
		onresults
	}: {
		results: NodeResult[];
		criticalPath: string[];
		deltas: Map<string, number>;
		pid: number;
		costs?: Record<string, NodeCost>;
		/** ms timestamp while the run goes: running bars end here */
		now?: number | null;
		selected?: string | null;
		/** null closes the side panel */
		onpick: (uniqueId: string | null) => void;
		/** null when the run has no log */
		onlog?: ((uniqueId: string) => void) | null;
		onresults: (uniqueId: string) => void;
	} = $props();

	let critOnly = $state(false);
	let perNode = $state(false);
	let width = $state(600);
	let hover = $state<{ bar: Bar; x: number; y: number } | null>(null);

	const model = $derived(buildTimeline(results, criticalPath, { now: now ?? undefined, perNode }));
	const LABEL_W = $derived(perNode ? 180 : 32);
	const axis = $derived(ticks(model.span));
	const plotW = $derived(Math.max(100, width - LABEL_W - 16));
	const scale = $derived(model.span > 0 ? plotW / model.span : 0);
	const rows = $derived(critOnly && criticalPath.length ? model.rows.map((r) => ({ ...r, bars: r.bars.filter((b) => b.critical) })).filter((r) => r.bars.length) : model.rows);

	// dbt v2 overlaps hundreds of nodes; past this many lanes, rows shrink to thin strips.
	const compact = $derived(!perNode && rows.length > 24);

	/** Colour only where it means something: errors, warnings and running nodes. */
	const tone = (s: string) => ({ error: 'err', warn: 'warn', running: 'accent' })[statusKind(s) as string] ?? 'neutral';
	const hasGlyph = (s: string) => ['error', 'warn', 'running', 'skipped'].includes(statusKind(s));
	const fmtDelta = (d: number | undefined) => (d == null ? 'not in previous run' : `${d >= 0 ? '+' : '-'}${formatDuration(Math.abs(d))} vs previous run`);
	const nowX = $derived(now != null && model.t0 != null ? ((now - model.t0) / 1000) * scale : null);

	const picked = $derived(selected ? (results.find((r) => r.uniqueId === selected) ?? null) : null);
	const pickedBar = $derived(selected ? (model.rows.flatMap((r) => r.bars).find((b) => b.uniqueId === selected) ?? null) : null);
	// rows, bytes and query id only for nodes that ran through
	const pickedCost = $derived(selected && picked && statusKind(picked.status) === 'success' ? costs[selected] : undefined);

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && picked) {
			onpick(null);
			e.stopPropagation();
		}
	}
</script>

<div class="wrap">
	<div class="tl">
		<div class="bar">
			{#if criticalPath.length}
				<label><input type="checkbox" bind:checked={critOnly} /> Critical path only</label>
			{:else}
				<span class="muted" title="loupe works out the critical path from a finished run's dependencies">{now != null ? 'Critical path when the run finishes' : 'No critical path for this run'}</span>
			{/if}
			<label><input type="checkbox" bind:checked={perNode} /> One row per node</label>
			<span class="legend muted">
				<span class="lk"><span class="key neutral"></span> passed</span>
				<span class="lk"><span class="key warn"><StatusGlyph status="warn" size={9} /></span> warned</span>
				<span class="lk"><span class="key err"><StatusGlyph status="error" size={9} /></span> failed</span>
				{#if results.some((r) => r.status === 'skipped')}<span class="lk"><StatusGlyph status="skipped" size={10} /> skipped</span>{/if}
				{#if now != null}<span class="lk"><span class="key accent"><StatusGlyph status="running" size={9} /></span> running</span>{/if}
				{#if criticalPath.length}<span class="lk"><span class="key neutral crit"></span> critical path</span>{/if}
			</span>
		</div>
		{#if model.rows.length}
			<div class="plot" class:compact class:pernode={perNode} bind:clientWidth={width}>
				<div class="axis" style:margin-left="{LABEL_W}px">
					{#each axis as t (t)}
						{#if nowX == null || Math.abs(t * scale - nowX) > 36}<span class="tick num" style:left="{t * scale}px">{formatDuration(t)}</span>{/if}
					{/each}
					{#if nowX != null}<span class="nowlabel num" style:left="{nowX}px">now</span>{/if}
				</div>
				{#each rows as row (row.lane)}
					<div class="row">
						{#if perNode}
							<button class="label nodename" class:on={selected === row.bars[0].uniqueId} onclick={() => onpick(row.bars[0].uniqueId)} title="{row.bars[0].name}, {row.bars[0].status}"
								><StatusGlyph status={row.bars[0].status} size={10} /><span class="ellipsis">{row.bars[0].name}</span></button
							>
						{:else}
							<span class="label muted num">{!compact || row.lane === 1 || row.lane % 10 === 0 ? row.lane : ''}</span>
						{/if}
						<div class="lane" style:width="{plotW}px">
							{#each axis as t (t)}<span class="grid" style:left="{t * scale}px"></span>{/each}
							{#if nowX != null}<span class="now" style:left="{nowX}px"></span>{/if}
							{#each row.bars as b (b.uniqueId)}
								{@const point = !b.running && b.end === b.start}
								{@const w = point ? 12 : Math.max(3, (b.end - b.start) * scale)}
								{@const glyph = !point && hasGlyph(b.status) && w >= 20 && !compact}
								{@const label = compact || perNode || point ? null : fitLabel(b.name, w - (glyph ? 14 : 0) - 8)}
								<button
									class="b {tone(b.status)}"
									class:crit={b.critical}
									class:sel={selected === b.uniqueId}
									class:running={b.running}
									class:point
									style:left="{b.start * scale - (point ? 6 : 0)}px"
									style:width="{w}px"
									aria-label="{b.name}, {b.status}, {formatDuration(b.end - b.start)}{b.critical ? ', on the critical path' : ''}"
									onclick={() => onpick(selected === b.uniqueId ? null : b.uniqueId)}
									onmouseenter={(e) => (hover = { bar: b, x: e.clientX, y: e.clientY })}
									onmousemove={(e) => hover && (hover = { ...hover, x: e.clientX, y: e.clientY })}
									onmouseleave={() => (hover = null)}
								>
									{#if point}
										<!-- took no time (skipped, cancelled): its glyph at that moment -->
										{#if !compact}<StatusGlyph status={b.status} size={10} />{/if}
									{:else if glyph || label}
										<!-- on a solid chip, so hatching and stripes never sit under the text -->
										<span class="lc">{#if glyph}<StatusGlyph status={b.status} size={10} />{/if}{#if label}<span class="bl">{label}</span>{/if}</span>
									{/if}
								</button>
							{/each}
						</div>
					</div>
				{/each}
			</div>
		{:else if now != null}
			<div class="empty muted">Waiting for the first node to start.</div>
		{:else}
			<div class="empty muted">No timing data for this run.</div>
		{/if}
		{#if hover}
			<div class="tip" style:left="{hover.x + 12}px" style:top="{hover.y + 12}px">
				<strong>{hover.bar.name}</strong>
				<div class="num">{formatDuration(hover.bar.end - hover.bar.start)} <span class="muted">{hover.bar.status}{hover.bar.critical ? ', critical path' : ''}</span></div>
				<div class="muted num">{fmtDelta(deltas.get(hover.bar.uniqueId))}</div>
			</div>
		{/if}
	</div>
	{#if picked}
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<aside class="side" aria-label="Node in this run" {onkeydown}>
			<div class="sh">
				<TypeGlyph type={picked.resourceType} />
				<strong class="mono ellipsis" title={picked.uniqueId}>{picked.name}</strong>
				<button class="ghost close" onclick={() => onpick(null)} aria-label="Close" title="Close (Esc)">Close</button>
			</div>
			<div class="st"><StatusGlyph status={picked.status} /> {picked.status}{#if pickedBar?.critical}<span class="chip">critical path</span>{/if}</div>
			<dl>
				<dt>Started</dt>
				<dd class="num">{picked.startedAt ? formatTime(picked.startedAt) : 'not started'}</dd>
				<dt>Finished</dt>
				<dd class="num">{picked.completedAt ? formatTime(picked.completedAt) : pickedBar?.running ? 'still running' : 'not finished'}</dd>
				<dt>Duration</dt>
				<dd class="num">{formatDuration(picked.executionTime ?? (pickedBar ? pickedBar.end - pickedBar.start : null))}</dd>
				<dt>Previous run</dt>
				<dd class="num">{fmtDelta(deltas.get(picked.uniqueId))}</dd>
				{#if pickedCost?.rowsAffected != null}<dt>Rows</dt><dd class="num">{formatCount(pickedCost.rowsAffected)}</dd>{/if}
				{#if pickedCost?.bytes != null}<dt>Bytes</dt><dd class="num">{formatBytes(pickedCost.bytes)}</dd>{/if}
				{#if pickedCost?.queryId}<dt>Query</dt><dd><QueryId id={pickedCost.queryId} /></dd>{/if}
			</dl>
			{#if picked.message}<pre class="msg mono" data-kind={statusKind(picked.status)}>{picked.message}</pre>{/if}
			<div class="acts">
				<a class="btn" href={nodeHref(pid, picked.uniqueId)}>Open {picked.resourceType === 'unit_test' ? 'unit test' : picked.resourceType}</a>
				{#if onlog}<button onclick={() => onlog(picked.uniqueId)}>Show log lines</button>{/if}
				<button onclick={() => onresults(picked.uniqueId)}>Show in results</button>
			</div>
		</aside>
	{/if}
</div>

<style>
	.wrap {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.tl {
		padding: 8px 16px 16px;
		overflow: auto;
		flex: 1;
		min-width: 0;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 16px;
		align-items: center;
		margin-bottom: 8px;
	}
	.bar label {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.legend {
		display: flex;
		gap: 12px;
		font-size: var(--fs-12);
	}
	.lk {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.key {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 18px;
		height: 12px;
		border-radius: 2px;
		background: color-mix(in srgb, var(--tone) 22%, var(--surface));
		border: 1px solid color-mix(in srgb, var(--tone) 60%, transparent);
		color: var(--tone);
		opacity: 0.55;
	}
	.key.crit {
		background: color-mix(in srgb, var(--tone) 40%, var(--surface));
		border: 2px solid color-mix(in srgb, var(--tone) 50%, var(--text));
		opacity: 1;
	}
	.neutral {
		--tone: var(--cat-6);
	}
	.err {
		--tone: var(--err);
	}
	.warn {
		--tone: var(--warn);
	}
	.accent {
		--tone: var(--accent);
	}
	.axis {
		position: relative;
		height: 18px;
		border-bottom: 1px solid var(--border);
	}
	.tick,
	.nowlabel {
		position: absolute;
		font-size: var(--fs-11);
		color: var(--muted);
		transform: translateX(-50%);
	}
	.tick:first-child {
		transform: none;
	}
	.nowlabel {
		color: var(--accent);
		font-weight: 600;
		background: var(--bg);
		padding: 0 2px;
	}
	.row {
		display: flex;
		align-items: center;
		height: 26px;
	}
	.pernode .row {
		height: 22px;
	}
	.label {
		width: 32px;
		flex: none;
		font-size: var(--fs-12);
		padding-right: 8px;
	}
	.nodename {
		width: 180px;
		border: none;
		background: none;
		height: 20px;
		padding: 0 8px 0 0;
		text-align: left;
		font-weight: 400;
		color: var(--text);
	}
	.nodename {
		display: flex;
		align-items: center;
		gap: 5px;
		min-width: 0;
	}
	.nodename.on {
		font-weight: 600;
	}
	.lane {
		position: relative;
		height: 18px;
	}
	.grid {
		position: absolute;
		top: -4px;
		bottom: -4px;
		border-left: 1px solid var(--border);
		opacity: 0.6;
	}
	.now {
		position: absolute;
		top: -4px;
		bottom: -4px;
		border-left: 2px solid var(--accent);
		z-index: 1;
	}
	.b {
		position: absolute;
		top: 0;
		height: 18px;
		padding: 0 3px;
		border-radius: 2px;
		background: color-mix(in srgb, var(--tone) 22%, var(--surface));
		border: 1px solid color-mix(in srgb, var(--tone) 55%, transparent);
		color: var(--text);
		display: flex;
		align-items: center;
		gap: 3px;
		overflow: hidden;
		font-weight: 400;
		font-size: var(--fs-12);
		white-space: nowrap;
		/* off the critical path: faded, thin stroke; on it: full strength, thick stroke */
		opacity: 0.55;
	}
	/* Status without colour at any width, compact rows included: failed bars are hatched,
	   warned bars striped, running bars dashed at their growing end. */
	/* doubled class: wins over the critical path's background shorthand */
	.b.b.err,
	.key.key.err {
		background-image: repeating-linear-gradient(135deg, transparent 0 3px, color-mix(in srgb, var(--tone) 70%, transparent) 3px 5px);
	}
	.b.b.warn,
	.key.key.warn {
		background-image: repeating-linear-gradient(90deg, transparent 0 3px, color-mix(in srgb, var(--tone) 70%, transparent) 3px 4px);
	}
	.b :global(svg) {
		color: var(--tone);
	}
	.b:hover {
		opacity: 1;
	}
	.b.crit {
		opacity: 1;
		background: color-mix(in srgb, var(--tone) 40%, var(--surface));
		border: 2px solid color-mix(in srgb, var(--tone) 50%, var(--text));
	}
	/* a node that took no time (skipped): its glyph at that moment, not a bar */
	.b.b.point {
		padding: 0;
		border: none;
		background: none;
		justify-content: center;
		opacity: 1;
	}
	.b.point :global(svg) {
		color: var(--muted);
	}
	.compact .b.b.point {
		width: 2px !important;
		margin-left: 5px;
		background: var(--muted);
	}
	.lc {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		min-width: 0;
		overflow: hidden;
		padding: 0 4px;
		height: 14px;
		border-radius: 2px;
		background: var(--surface);
	}
	.b.running {
		border-right-style: dashed;
	}
	.b.sel {
		opacity: 1;
		outline: 2px solid var(--accent);
		outline-offset: 1px;
		z-index: 2;
	}
	.bl {
		overflow: hidden;
		line-height: 14px;
	}
	.compact .row {
		height: 7px;
	}
	.compact .label {
		font-size: var(--fs-11);
		line-height: 7px;
	}
	.compact .lane,
	.compact .b {
		height: 5px;
		padding: 0;
		border-width: 0;
	}
	.compact .grid,
	.compact .now {
		top: -1px;
		bottom: -1px;
	}
	.empty {
		padding: 24px 0;
	}
	.tip {
		position: fixed;
		z-index: 50;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		padding: 6px 10px;
		pointer-events: none;
		font-size: var(--fs-12);
	}
	.side {
		width: 320px;
		flex: none;
		border-left: 1px solid var(--border);
		padding: 12px 16px;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.sh {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.sh strong {
		min-width: 0;
		flex: 1;
	}
	.close {
		height: 22px;
		padding: 0 6px;
		color: var(--muted);
		font-weight: 400;
	}
	.st {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 4px 12px;
		margin: 0;
		font-size: var(--fs-12);
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
	}
	.msg {
		margin: 0;
		white-space: pre-wrap;
		word-break: break-word;
		font-size: var(--fs-12);
		max-height: 220px;
		overflow: auto;
	}
	.msg[data-kind='error'] {
		color: var(--err);
	}
	.msg[data-kind='warn'] {
		color: var(--warn);
	}
	.acts {
		display: flex;
		flex-wrap: wrap;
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
</style>
