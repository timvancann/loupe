<script lang="ts">
	// One bar per run, oldest left: height is the duration, fill is the status, and each bar links to
	// its run. Every bar has its status glyph under it and a label saying status and duration, so the
	// status never rests on colour alone. The tallest run's duration labels the top of the scale.
	import { formatDuration } from '#lib/format.ts';
	import { statusKind } from '#lib/status.ts';
	import StatusGlyph from './StatusGlyph.svelte';

	type Bar = { runId: number; value: number; status: string; command: string };
	let { bars, href, height = 40 }: { bars: Bar[]; href: (runId: number) => string; height?: number } = $props();

	const max = $derived(Math.max(1e-6, ...bars.map((b) => b.value)));
</script>

<div class="rb" style:--h="{height}px">
	<div class="scale num">
		<span>{formatDuration(max)}</span>
		<span>0</span>
	</div>
	<div class="bars">
		{#each bars as b (b.runId)}
			{@const kind = statusKind(b.status)}
			<a class="col" href={href(b.runId)} title="{b.command}: {b.status}, {formatDuration(b.value)}" aria-label="Run {b.runId}, {b.command}: {b.status}, {formatDuration(b.value)}">
				<span class="track"><span class="bar {kind}" style:height="{Math.max(2, (b.value / max) * height)}px"></span></span>
				<span class="g" aria-hidden="true"><StatusGlyph status={b.status} size={8} /></span>
			</a>
		{/each}
	</div>
</div>

<style>
	.rb {
		display: flex;
		align-items: flex-start;
		gap: 6px;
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
		gap: 3px;
	}
	.col {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 2px;
		width: 10px;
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
		border-radius: 1px 1px 0 0;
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
