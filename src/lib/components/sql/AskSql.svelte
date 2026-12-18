<script lang="ts">
	import { onDestroy, tick } from 'svelte';
	import { api, inTauri, type QueryContext, type QueryDraft } from '#lib/api.ts';
	import { agents, clients } from '#lib/stores/agents.svelte.ts';
	import CodeView from '#lib/components/common/CodeView.svelte';

	let { pid, hasDraft, useDraft }: { pid: number; hasDraft: boolean; useDraft: (draft: QueryDraft) => void } = $props();
	let dialog = $state<HTMLDialogElement>()!;
	let input = $state<HTMLTextAreaElement>()!;
	let opened = $state(false);
	let question = $state('');
	let context = $state.raw<QueryContext | null>(null);
	let draft = $state.raw<QueryDraft | null>(null);
	let error = $state('');
	let request = $state('');
	const agent = $derived(agents.choose(agents.installed ?? []));
	const model = $derived(agent ? agents.prefs.models[agent] : '');

	async function open() {
		void agents.refresh();
		opened = true;
		dialog.showModal();
		await tick();
		input?.focus();
	}

	// Only local index reads while typing. Discard out-of-order results.
	$effect(() => {
		const text = question.trim();
		const descriptions = agents.prefs.descriptions;
		const project = pid;
		context = null;
		error = '';
		if (!opened || !text || draft) return;
		let current = true;
		const timer = setTimeout(async () => {
			try {
				const result = await api.queryContext(project, text, descriptions);
				if (current) context = result;
			} catch (e) {
				if (current) error = String(e);
			}
		}, 250);
		return () => { current = false; clearTimeout(timer); };
	});

	function stop() {
		if (request) void api.cancelSummary(request).catch(() => {});
		request = '';
	}
	onDestroy(stop);

	async function generate() {
		if (!agent || !context || request) return;
		const id = crypto.randomUUID();
		request = id;
		error = '';
		try {
			const result = await api.draftQuery(pid, {
				request: id, question: question.trim(), context, agent, model, descriptions: agents.prefs.descriptions
			});
			if (request === id) draft = result;
		} catch (e) {
			if (request === id) error = String(e);
		} finally {
			if (request === id) {
				request = '';
				await tick();
				dialog.querySelector<HTMLButtonElement>('footer .primary, footer button:last-child')?.focus();
			}
		}
	}

	async function revise() {
		draft = null;
		await tick();
		input.focus();
	}
</script>

<button onclick={open} title="Describe a query in your own words">Ask SQL</button>
<dialog bind:this={dialog} aria-labelledby="ask-title" onkeydown={e => e.stopPropagation()} onclose={() => { stop(); opened = false; }}>
	<header>
		<h2 id="ask-title">Ask SQL</h2>
		{#if !request && !draft}<button class="ghost" onclick={() => agents.settingsOpen = true}>Settings</button>{/if}
	</header>
	{#if draft}
		<h3>{draft.title}</h3>
		<div class="preview"><CodeView code={draft.sql} /></div>
		{#if draft.assumptions.trim()}<details><summary>Assumptions</summary><p>{draft.assumptions}</p></details>{/if}
		<p class="muted">{draft.sql.includes('{%') ? 'Open Compiled in the editor to review the expanded SQL before running it.' : 'Review the SQL before running it.'} {hasDraft ? 'Your previous draft will be saved in query history.' : ''}</p>
	{:else}
		<label for="question">What question should the SQL answer?</label>
		<textarea id="question" bind:this={input} bind:value={question} disabled={!!request} maxlength="2000" rows="4" placeholder="How many orders were placed last month, grouped by status?"></textarea>
		{#if request}
			<p role="status">Writing SQL with {clients[agent]}…</p>
		{:else if agents.error}
			<p role="alert">{agents.error}</p>
		{:else if !agents.installed}
			<p role="status">Checking clients…</p>
		{:else if !agent}
			<p>No client detected. Open Settings to set up Claude Code or Codex.</p>
		{:else}
			<p>{clients[agent]} · {model || 'Client default'}{#if agent !== agents.prefs.preferred} · Preferred client unavailable{/if}</p>
			{#if context}
				<details>
					<summary>Review context · {context.adapter} · {context.assets.length} of {context.total} assets</summary>
					<div class="metadata">
						{#each context.assets as asset}<pre>{asset}</pre>{/each}
					</div>
				</details>
			{:else if question.trim() && !error}
				<p role="status">Finding relevant assets…</p>
			{/if}
			<p class="muted">{inTauri ? 'Generate sends your question and the listed metadata to the selected provider. Usage charges may apply.' : 'Browser demo · Returns an example. No data leaves Loupe.'} Your editor text stays local. Nothing runs automatically.</p>
		{/if}
	{/if}
	{#if error}<p role="alert">{error}</p>{/if}
	<footer>
		<button onclick={() => dialog.close()}>{request ? 'Stop' : 'Close'}</button>
		{#if draft}
			<button onclick={revise}>Edit question</button>
			<button class="primary" onclick={() => { if (draft) useDraft(draft); draft = null; dialog.close(); }}>Use in editor</button>
		{:else if !request}
			<button class="primary" disabled={!context || !agent} onclick={generate}>Generate SQL</button>
		{/if}
	</footer>
</dialog>

<style>
	dialog { color: var(--text); background: var(--surface); width: min(620px, 90vw); padding: 22px; border: 1px solid var(--border); border-radius: 12px; line-height: 1.5; overflow-wrap: anywhere; }
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	header, footer { display: flex; align-items: center; gap: 8px; }
	header { justify-content: space-between; margin-bottom: 16px; }
	h2 { margin: 0; font-size: 18px; }
	textarea { display: block; width: 100%; margin-top: 6px; font: inherit; padding: 10px; resize: vertical; color: var(--text); background: var(--bg); border-radius: 6px; border: 1px solid var(--border); }
	summary { color: var(--accent); cursor: pointer; }
	.metadata { max-height: 22vh; overflow: auto; }
	pre { white-space: pre-wrap; font-size: var(--fs-12); }
	.preview { height: min(32vh, 260px); background: var(--bg); border: 1px solid var(--border); }
	footer { justify-content: flex-end; margin-top: 20px; }
	[role="alert"] { color: var(--err); }
</style>
