<script lang="ts">
	import { app } from '#lib/stores/app.svelte.ts';
	import StatusGlyph from './StatusGlyph.svelte';
</script>

{#if app.toast}
	<div class="toast" role="status">
		{#if app.toast.kind === 'error'}<StatusGlyph status="error" />{/if}
		<span>{app.toast.text}</span>
		<button class="ghost" onclick={() => (app.toast = null)} aria-label="Dismiss">Close</button>
	</div>
{/if}

<style>
	.toast {
		position: fixed;
		right: 16px;
		bottom: 48px;
		max-width: 460px;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 8px 8px 12px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 50;
	}
	span {
		flex: 1;
		white-space: pre-wrap;
	}
</style>
