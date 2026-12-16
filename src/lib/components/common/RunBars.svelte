<script lang="ts">
	// One bar per run, oldest left: height is the duration, fill is the status, and each bar links to
	// its run. Every bar has its status glyph under it and a label saying status and duration, so the
	// status never rests on colour alone. The tallest run's duration labels the top of the scale.
	import { assetDuration } from '#lib/nodeHistory.ts';
	import { formatTime } from '#lib/format.ts';
	import { statusKind } from '#lib/status.ts';
	import StatusGlyph from './StatusGlyph.svelte';

	type Bar = { runId: number; value: number; status: string; command: string; at: string | null };
	let { bars, href, height = 40 }: { bars: Bar[]; href: (runId: number) => string; height?: number } = $props();

	const max = $derived(Math.max(0, ...bars.map((b) => b.value)));
</script>

<div class="rb" style:--h="{height}px">
	<div class="scale num">
		<span>{assetDuration(max)}</span>
		<span>0</span>
	</div>
	<div class="bars">
		{#each bars as b (b.runId)}
			{@const kind = statusKind(b.status)}
			{@const label = ['Run #' + b.runId, formatTime(b.at), b.command, b.status, assetDuration(b.value)].filter(Boolean).join(' · ')}
			<a class="col" href={href(b.runId)} title={label} aria-label={label}>
				<span class="track"><span class="bar {kind}" style:height="{Math.max(2, (b.value / (max || 1)) * height)}px"></span></span>
				<span class="g" aria-hidden="true"><StatusGlyph status={b.status} size={8} /></span>
			</a>
		{/each}
	</div>
</div>
<div class="dates muted">
	<span>{formatTime(bars[0].at)}</span>
	{#if bars.length > 1}<span>{formatTime(bars[bars.length - 1].at)}</span>{/if}
</div>

<style>
	.rb {
		display: flex;
		align-items: flex-start;
		gap: 6px;
		margin-bottom: 3px;
	}
	.dates {
		display: flex;
		justify-content: space-between;
		flex-wrap: wrap;
		font-size: var(--fs-11);
		margin-bottom: 8px;
	}
	.scale {
		display: flex;
		flex-direction: column;
		justify-content: space-between;
		align-items: flex-end;
		height: var(--h);
		font-size: var(--fs-11);
		color: var(--muted);
		line-height: 1;
	}
	.bars {
		display: flex;
		align-items: flex-start;
		flex: 1;
		min-width: 0;
		gap: 2px;
	}
	.col {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 2px;
		flex: 1;
		min-width: 0;
		border-radius: 2px;
	}
	.col:hover .bar {
		opacity: 0.75;
	}
	.track {
		display: flex;
		align-items: flex-end;
		height: var(--h);
		width: 100%;
		border-bottom: 1px solid var(--border);
	}
	.bar {
		width: 100%;
		max-width: 32px;
		margin: 0 auto;
		border-radius: 2px 2px 0 0;
		background: var(--muted);
	}
	.bar.success {
		background: var(--ok);
	}
	.bar.error {
		background: var(--err);
	}
	.bar.warn {
		background: var(--warn);
	}
	.g {
		height: 8px;
		display: flex;
	}
</style>
