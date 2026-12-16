<script lang="ts">
	// An empty area that says what goes here and how to fill it: a title, a hint, optionally the
	// key that does it and one example action to click.
	// The hint can be markup instead (children), e.g. with a monospace flag in it.
	import type { Snippet } from 'svelte';
	let {
		title,
		hint = '',
		shortcut = null,
		action = null,
		children
	}: {
		title: string;
		hint?: string;
		shortcut?: { keys: string; label: string } | null;
		action?: { label: string; onclick: () => void } | null;
		children?: Snippet;
	} = $props();
</script>

<div class="es">
	<p class="title">{title}</p>
	{#if children}<p class="hint">{@render children()}</p>{:else if hint}<p class="hint">{hint}</p>{/if}
	{#if shortcut || action}
		<div class="do">
			{#if shortcut}<span class="key"><kbd>{shortcut.keys}</kbd> {shortcut.label}</span>{/if}
			{#if action}<button onclick={action.onclick}>{action.label}</button>{/if}
		</div>
	{/if}
</div>

<style>
	.es {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 4px;
		padding: 32px 24px;
		max-width: 64ch;
	}
	p {
		margin: 0;
	}
	.title {
		font-size: var(--fs-15);
		font-weight: 600;
	}
	.hint {
		color: var(--muted);
	}
	.do {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px 16px;
		margin-top: 8px;
	}
	.key {
		color: var(--muted);
	}
	button {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
