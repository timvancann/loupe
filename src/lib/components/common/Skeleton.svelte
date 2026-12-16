<script lang="ts">
	// Loading placeholder: rows at table-row height with bars in --raised. The label is for screen
	// readers; the bars pulse gently unless reduced motion is asked for.
	let { rows = 6, label = 'Loading' }: { rows?: number; label?: string } = $props();
	// fixed widths, so the shape doesn't jump between renders
	const WIDTHS = [72, 54, 64, 40, 58, 46, 68, 50];
</script>

<div class="sk" role="status" aria-busy="true" aria-label={label}>
	{#each { length: rows } as _, i (i)}
		<div class="row"><span class="bar" style:width="{WIDTHS[i % WIDTHS.length]}%"></span></div>
	{/each}
</div>

<style>
	.sk {
		padding: 4px 16px;
	}
	.row {
		height: var(--table-row);
		display: flex;
		align-items: center;
		border-bottom: 1px solid var(--border-subtle);
	}
	.bar {
		height: 10px;
		border-radius: 2px;
		background: var(--raised);
		animation: pulse 1.4s ease-in-out infinite;
	}
	@keyframes pulse {
		50% {
			opacity: 0.55;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.bar {
			animation: none;
		}
	}
</style>
