<script lang="ts">
	// README.md (rendered, sanitised), dbt_project.yml and profiles.yml (highlighted, read-only,
	// secrets masked by the backend) as tabs, only for the files that exist.
	import { api, type ProjectFile } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { isWebUrl } from '#lib/links.ts';
	import { renderMarkdown } from '#lib/markdown.ts';
	import CodeView from '#lib/components/common/CodeView.svelte';

	let { pid }: { pid: number } = $props();
	let files = $state.raw<ProjectFile[]>([]);
	let current = $state<string | null>(null);

	$effect(() => {
		void app.version;
		const id = pid;
		api.projectFiles(id).then(
			(f) => {
				if (id !== pid) return;
				files = f;
				if (!f.some((x) => x.name === current)) current = f[0]?.name ?? null;
			},
			(e) => app.error(e)
		);
	});

	const file = $derived(files.find((f) => f.name === current) ?? null);
	const isMd = $derived(!!file && file.name.toLowerCase().endsWith('.md'));
	const html = $derived(file && isMd ? renderMarkdown(file.content) : '');
	const codeHeight = $derived(file ? Math.min(file.content.split('\n').length * 19.2 + 20, 520) : 0);

	// Links in the README open in the system browser, never inside the app window.
	function onclick(e: MouseEvent) {
		const a = (e.target as HTMLElement).closest('a');
		if (!a) return;
		e.preventDefault();
		const href = a.getAttribute('href');
		if (isWebUrl(href)) api.openUrl(href.trim()).catch((err) => app.error(err));
	}
</script>

{#if files.length}
	<section class="files">
		<div class="tabs" role="tablist">
			{#each files as f (f.name)}
				<button role="tab" aria-selected={current === f.name} class:on={current === f.name} onclick={() => (current = f.name)}>{f.name}</button>
			{/each}
		</div>
		{#if file}
			{#if file.masked || file.truncated}
				<div class="note muted">
					{#if file.masked}{file.masked} secret {file.masked === 1 ? 'value' : 'values'} hidden.{/if}
					{#if file.truncated}Only the first 512 KB is shown.{/if}
				</div>
			{/if}
			{#if isMd}
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
				<div class="md" {onclick}>{@html html}</div>
			{:else}
				{#key file.name}
					<div class="code" style:height="{codeHeight}px"><CodeView code={file.content} lang="yaml" /></div>
				{/key}
			{/if}
		{/if}
	</section>
{/if}

<style>
	.files {
		margin-top: 32px;
		border-top: 1px solid var(--border);
	}
	.tabs {
		margin-bottom: 8px;
	}
	.note {
		font-size: var(--fs-12);
		margin: 4px 0 8px;
	}
	.code {
		border: 1px solid var(--border);
		border-radius: var(--radius);
	}
	.md {
		max-width: 80ch;
		line-height: 1.55;
		overflow-wrap: anywhere;
	}
	.md :global(h1) {
		font-size: var(--fs-18);
		font-weight: 600;
		margin: 12px 0 8px;
	}
	.md :global(h2),
	.md :global(h3) {
		font-size: var(--fs-15);
		font-weight: 600;
		margin: 16px 0 6px;
	}
	.md :global(p),
	.md :global(ul),
	.md :global(ol) {
		margin: 0 0 10px;
	}
	.md :global(code) {
		font-family: var(--font-mono);
		font-size: var(--fs-12);
		background: var(--raised);
		border-radius: 3px;
		padding: 1px 4px;
	}
	.md :global(pre) {
		background: var(--raised);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		padding: 8px 12px;
		overflow-x: auto;
		margin: 0 0 12px;
	}
	.md :global(pre code) {
		background: none;
		padding: 0;
	}
	.md :global(a:not([href])) {
		color: var(--text);
		text-decoration: none;
		cursor: text;
	}
	.md :global(table) {
		border-collapse: collapse;
		margin: 0 0 12px;
	}
	.md :global(th),
	.md :global(td) {
		border: 1px solid var(--border);
		padding: 4px 8px;
	}
	.md :global(blockquote) {
		margin: 0 0 10px;
		padding-left: 12px;
		color: var(--muted);
	}
</style>
