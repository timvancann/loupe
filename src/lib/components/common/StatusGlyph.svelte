<script lang="ts">
	// Status is never colour alone, every kind has its own shape: filled circle (success), x (error),
	// triangle (warn), spinning ring (running), clock (stale), slashed circle (skipped), dashed ring
	// (never run). 'none' draws nothing.
	import { statusKind } from '#lib/status.ts';

	let { status, size = 12 }: { status: string | null | undefined; size?: number } = $props();
	const kind = $derived(statusKind(status));
</script>

{#if kind !== 'none'}
	<svg class="g {kind}" width={size} height={size} viewBox="0 0 12 12" role="img" aria-label={status ?? ''}>
		<title>{status}</title>
		{#if kind === 'success'}
			<circle cx="6" cy="6" r="4.5" fill="currentColor" />
		{:else if kind === 'error'}
			<path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
		{:else if kind === 'warn'}
			<path d="M6 1.2l5 9.3H1z" fill="currentColor" />
		{:else if kind === 'running'}
			<circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" stroke-opacity="0.3" stroke-width="1.6" />
			<path class="spin" d="M6 1.8a4.2 4.2 0 0 1 4.2 4.2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
		{:else if kind === 'stale'}
			<circle cx="6" cy="6" r="4.6" fill="none" stroke="currentColor" stroke-width="1.4" />
			<path d="M6 3.4V6l1.9 1.3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
		{:else if kind === 'skipped'}
			<circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" stroke-width="1.4" />
			<path d="M3 9l6-6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
		{:else}
			<circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-dasharray="1.9 1.4" />
		{/if}
	</svg>
{/if}

<style>
	.g {
		flex: none;
		vertical-align: -1px;
	}
	.success {
		color: var(--ok);
	}
	.error {
		color: var(--err);
	}
	.warn,
	.stale {
		color: var(--warn);
	}
	.running {
		color: var(--accent);
	}
	.skipped,
	.never {
		color: var(--muted);
	}
	.spin {
		transform-origin: 6px 6px;
		animation: spin 1s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.spin {
			animation: none;
		}
	}
</style>
