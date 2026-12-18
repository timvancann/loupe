<script lang="ts">
	import { onMount } from 'svelte';
	import { structuredPatch } from 'diff';
	import { api, type BuildCheck } from '#lib/api.ts';
	import { runHref } from '#lib/paths.ts';

	let { pid, check, name, close }: { pid: number; check: BuildCheck; name: string; close: () => void } = $props();
	let dialog: HTMLDialogElement;
	let index = $state(0);
	const cause = $derived(check.causes[index]);
	const fields = $derived(api.buildDiff(pid, check.runId!, cause));
	onMount(() => dialog.showModal());
</script>

<dialog bind:this={dialog} onclose={close} onkeydown={e => e.stopPropagation()} aria-labelledby="why-title">
	<header>
		<h2 id="why-title">{name} · Definition changes</h2>
		<button class="small" onclick={() => dialog.close()}>Close</button>
	</header>
	<p><a href={runHref(pid, check.runId!)}>− Run #{check.runId}</a> &nbsp; / &nbsp; + Current project</p>
	{#if check.causes.length > 1}
		<select aria-label="Changed definition" bind:value={index}>
			{#each check.causes as id, i}<option value={i}>{id}</option>{/each}
		</select>
	{:else}
		<code>{cause}</code>
	{/if}
	{#await fields}
		<p role="status">Comparing saved definitions…</p>
	{:then changes}
		{#each changes as field}
			{@const patch = structuredPatch('', '', field.before, field.after, '', '', { context: 3, timeout: 100 })}
			<h3>{field.field}</h3>
			{#if patch}
				<div class="patch mono">
					{#each patch.hunks as hunk}
						<div class="muted">@@ −{hunk.oldStart} +{hunk.newStart} @@</div>
						{#each hunk.lines as line}
							<div class:add={line.startsWith('+')} class:del={line.startsWith('-')}>{line}</div>
						{/each}
					{/each}
				</div>
			{:else}
				<p>This field is too large to compare inline.</p>
			{/if}
		{:else}
			<p>No visible field difference in these snapshots.</p>
		{/each}
	{:catch error}
		<p role="alert">{String(error)}</p>
	{/await}
</dialog>

<style>
	dialog { padding: 20px; width: min(810px, 94vw); max-height: 85vh; border-radius: 12px; color: var(--text); background: var(--surface); border: 1px solid var(--border); }
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
	h2 { font-size: 16px; margin: 0; overflow-wrap: anywhere; }
	h3 { font-size: 13px; margin: 16px 0 6px; }
	code { overflow-wrap: anywhere; }
	select { max-width: 100%; }
	.patch { white-space: pre; overflow: auto; max-height: 48vh; background: var(--bg); line-height: 1.65; user-select: text; }
	.patch div { padding: 0 10px; min-width: 100%; width: max-content; }
	.add { background: color-mix(in srgb, var(--ok) 16%, var(--bg)); }
	.del { background: color-mix(in srgb, var(--err) 16%, var(--bg)); }
</style>
