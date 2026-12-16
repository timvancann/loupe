<script lang="ts">
	import { assetDuration, type AssetTrend } from '#lib/nodeHistory.ts';
	import { formatTime } from '#lib/format.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { trend, href, zoom }: {
		trend: AssetTrend;
		href: (id: number) => string;
		zoom: (day: number) => void;
	} = $props();

	const daily = $derived(trend.days.length > 0);
	const series = $derived(daily ? trend.days : trend.rolling);
	const top = $derived((daily ? trend.days.map((d) => d.high) : trend.points.map((p) => p.value))
		.reduce((max, v) => Math.max(max, v), trend.previous ?? 0) || 1);
	const x = (time: number) => trend.to === trend.from ? 50 : 100 * (time - trend.from) / (trend.to - trend.from);
	const y = (value: number) => 100 - 100 * value / top;
	// Centre each daily bucket in its visible part, including a partial first or last day.
	function dayX(time: number) {
		const next = new Date(time).setHours(24, 0, 0, 0);
		return x((Math.max(time, trend.from) + Math.min(next, trend.to)) / 2);
	}
	const line = $derived(series.map((p) => [daily ? dayX(p.time) : x(p.time), y(p.value)].join(',')).join(' '));
	const band = $derived([
		...trend.days.map((d) => [dayX(d.time), y(d.high)]),
		...trend.days.slice().reverse().map((d) => [dayX(d.time), y(d.low)])
	].map((pair) => pair.join(',')).join(' '));
	const labels = $derived(new Intl.DateTimeFormat(undefined, trend.to - trend.from <= 86400000
		? { hour: 'numeric', minute: '2-digit' }
		: { month: 'short', day: 'numeric', year: trend.to - trend.from > 31536000000 ? '2-digit' : undefined }));
</script>

<div class="chart num">
	<div class="scale muted">
		<span>{assetDuration(top)}</span>
		<span>{assetDuration(top / 2)}</span>
		<span>0</span>
	</div>
	<div class="plot">
		<svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
			<path d="M0 0H100M0 50H100M0 100H100" stroke="var(--border)" />
			{#if daily}<polygon points={band} fill="var(--accent)" opacity="0.16" />{/if}
			{#if trend.previous != null}
				<line x1="0" x2="100" y1={y(trend.previous)} y2={y(trend.previous)} stroke="var(--muted)" stroke-dasharray="4 3" />
			{/if}
			<polyline points={line} fill="none" stroke="var(--accent)" stroke-width="2" stroke-linejoin="round" />
		</svg>
		{#if daily}
			{#each trend.days as d (d.time)}
				{@const label = [new Date(d.time).toLocaleDateString(), d.count + ' timed runs', d.errors + ' failed', 'Median ' + assetDuration(d.value), 'P10–P90 ' + assetDuration(d.low) + ' – ' + assetDuration(d.high)].join(' · ')}
				<button class="day" class:failed={d.errors > 0} title={label} aria-label="Show runs for {label}" style:left="{dayX(d.time)}%" style:top="{y(d.value)}%" onclick={() => zoom(d.time)}></button>
			{/each}
		{:else}
			{#each trend.points as p (p.runId)}
				{@const label = ['Run #' + p.runId, formatTime(p.at), p.command, p.status, assetDuration(p.value)].join(' · ')}
				<a href={href(p.runId)} title={label} aria-label={label} style:left="{x(p.time)}%" style:top="{y(p.value)}%">
					<StatusGlyph status={p.status} size={12} />
				</a>
			{/each}
		{/if}
		<div class="dates muted">
			{#each (trend.from === trend.to ? [0.5] : [0, 0.5, 1]) as fraction}
				<span>{labels.format(trend.from + (trend.to - trend.from) * fraction)}</span>
			{/each}
		</div>
	</div>
</div>
<div class="legend muted">
	{#if daily}
		<span class="key band">Daily median · P10–P90</span>
		{#if trend.days.some((d) => d.errors)}<span class="failure">◆ Failure</span>{/if}
		<span>Select a day to see runs</span>
	{:else if series.length > 1}
		<span class="key">Rolling median · 7 successful runs</span>
	{/if}
	{#if trend.previous != null}
		<span class="key previous">Previous median {assetDuration(trend.previous)}</span>
	{/if}
</div>

<style>
	.chart {
		display: flex;
		gap: 12px;
		margin: 18px 12px 30px 0;
		height: 120px;
		font-size: var(--fs-11);
	}
	.scale {
		display: flex;
		flex-direction: column;
		justify-content: space-between;
		align-items: end;
		margin-block: -8px;
	}
	.plot {
		position: relative;
		flex: 1;
	}
	svg {
		width: 100%;
		height: 100%;
		overflow: visible;
	}
	svg > * {
		vector-effect: non-scaling-stroke;
	}
	.plot a, button.day {
		display: grid;
		place-items: center;
		position: absolute;
		transform: translate(-50%, -50%);
		width: 14px;
		height: 14px;
		border: none;
		border-radius: 50%;
		padding: 0;
		background: var(--bg);
	}
	button.day, button.day:hover:not(:disabled) {
		width: 9px;
		height: 9px;
		background: var(--accent);
		border: 1px solid var(--surface);
	}
	button.day.failed {
		background: var(--err);
		transform: translate(-50%, -50%) rotate(45deg);
		border-radius: 1px;
	}
	.failure { color: var(--err); }
	.plot :is(a, button):is(:hover, :focus-visible) {
		z-index: 1;
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.dates {
		display: flex;
		position: absolute;
		inset: calc(100% + 9px) -6px auto;
		justify-content: space-between;
	}
	.dates span:only-child { margin: auto; }
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 14px;
		font-size: var(--fs-11);
		margin-bottom: 10px;
	}
	.key::before {
		content: '';
		display: inline-block;
		width: 16px;
		margin-right: 5px;
		vertical-align: middle;
		border-top: 2px solid var(--accent);
	}
	.band::before { box-shadow: 0 0 0 3px var(--selected); }
	.previous::before { border-top: 1px dashed var(--muted); }
</style>
