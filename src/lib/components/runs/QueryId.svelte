<script lang="ts">
	// A warehouse query id (ruling 15). loupe knows no account URL, so it links nowhere: the id is
	// shortened, whole in its title, with a button that copies it.
	import { app } from '#lib/stores/app.svelte.ts';

	let { id }: { id: string } = $props();
	const short = $derived(id.length > 14 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id);

	async function copy(e: MouseEvent) {
		e.stopPropagation();
		try {
			await navigator.clipboard.writeText(id);
			app.notify('Copied the query id');
		} catch {
			app.notify(id);
		}
	}
</script>

<span class="q">
	<span class="mono id" title="Query id {id}">{short}</span>
	<button class="ghost copy" onclick={copy} title="Copy query id {id}" aria-label="Copy query id">Copy</button>
</span>

<style>
	.q {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		white-space: nowrap;
	}
	.id {
		font-size: var(--fs-12);
		color: var(--muted);
	}
	.copy {
		height: 18px;
		padding: 0 4px;
		font-size: var(--fs-11);
		font-weight: 400;
		color: var(--muted);
	}
</style>
