<script lang="ts">
	// One source table's loaded-at age over its stored checks, oldest left. Bar height is the age
	// against the error limit; a dashed line marks warn and a solid one error. Status never rests
	// on colour: a warned check has a small triangle above its bar, a failed one an x. Each bar's
	// title has the check time, age and status.
	import type { FreshnessSeries } from '#lib/api.ts';
	import { formatSecs } from '#lib/health.ts';
	import { formatAge, formatTime } from '#lib/format.ts';
	import { app } from '#lib/stores/app.svelte.ts';

	let { series, width = 180, height = 26 }: { series: FreshnessSeries; width?: number; height?: number } = $props();

	/** room above the bars for the status markers */
	const MARK = 6;
	const ages = $derived(series.points.map((p) => p.ageSecs ?? 0));
	const top = $derived(Math.max(1, ...ages, (series.errorAfter ?? 0) * 1.15, (series.warnAfter ?? 0) * 1.3));
	const step = $derived(series.points.length ? width / Math.max(series.points.length, 12) : 0);
	const y = (secs: number) => height - (Math.min(secs, top) / top) * (height - MARK - 1);
	const tone = (s: string) => (s === 'error' || s === 'runtime error' ? 'err' : s === 'warn' ? 'warn' : 'ok');
</script>

<div class="strip" style:width="{width}px">
<svg {width} {height} viewBox="0 0 {width} {height}" role="img" aria-label="{series.name}: loaded-at age over the last {series.points.length} checks">
	{#each series.points as p, i (p.checkedAt)}
		{@const a = p.ageSecs ?? 0}
		{@const t = tone(p.status)}
		{@const cx = i * step + step / 2}
		<rect class={t} x={i * step + 0.5} y={y(a)} width={Math.max(1, step - 1.5)} height={Math.max(1, height - y(a))} rx="1">
			<title>{formatTime(p.checkedAt)}: {p.ageSecs == null ? 'no loaded-at value' : `${formatSecs(p.ageSecs)} old`}, {p.status}</title>
		</rect>
		{#if t === 'warn'}
			<path class="mark warn" d="M{cx} 0.5 L{cx + 2.6} {MARK - 1} L{cx - 2.6} {MARK - 1} Z" />
		{:else if t === 'err'}
			<path class="mark err x" d="M{cx - 2} 1 L{cx + 2} {MARK - 1} M{cx + 2} 1 L{cx - 2} {MARK - 1}" />
		{/if}
	{/each}
	{#if series.warnAfter != null}<line class="lim" x1="0" x2={width} y1={y(series.warnAfter)} y2={y(series.warnAfter)} stroke-dasharray="3 2" />{/if}
	{#if series.errorAfter != null}<line class="lim" x1="0" x2={width} y1={y(series.errorAfter)} y2={y(series.errorAfter)} />{/if}
</svg>
	{#if series.points.length}
		<div class="axis num">
			<span>{formatAge(series.points[0].checkedAt, app.now)}</span>
			<span>{series.points.length} {series.points.length === 1 ? 'check' : 'checks'}</span>
			<span>{formatAge(series.points.at(-1)!.checkedAt, app.now)}</span>
		</div>
	{/if}
</div>

<style>
	svg {
		display: block;
		overflow: visible;
	}
	rect.ok {
		fill: var(--cat-6);
	}
	rect.warn,
	.mark.warn {
		fill: var(--warn);
	}
	rect.err {
		fill: var(--err);
	}
	.mark.x {
		fill: none;
		stroke: var(--err);
		stroke-width: 1.4;
		stroke-linecap: round;
	}
	.axis {
		display: flex;
		justify-content: space-between;
		font-size: var(--fs-11);
		color: var(--muted);
		line-height: 1.2;
		margin-top: 1px;
	}
	.lim {
		stroke: var(--muted);
		stroke-width: 1;
	}
</style>
