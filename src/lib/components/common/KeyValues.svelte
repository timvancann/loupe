<script lang="ts">
	// Key/value rows for config and meta: keys mono and muted, values on one line (nested
	// values rendered compactly, the full value in the tooltip).
	import { formatValue } from '#lib/format.ts';

	let { entries }: { entries: { key: string; value: unknown }[] } = $props();
</script>

<dl>
	{#each entries as e (e.key)}
		{@const text = formatValue(e.value)}
		<dt class="mono muted">{e.key}</dt>
		<dd class="mono" title={text}>{text}</dd>
	{/each}
</dl>

<style>
	dl {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		column-gap: 16px;
		row-gap: 2px;
		margin: 0 0 20px;
	}
	dt,
	dd {
		margin: 0;
		line-height: 22px;
		min-width: 0;
	}
	dd {
		overflow-wrap: anywhere;
	}
</style>
