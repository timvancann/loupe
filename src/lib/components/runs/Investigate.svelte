<script lang="ts">
	import { api, inTauri, type AgentReport, type CodingAgent, type Investigation } from '#lib/api.ts';
	import { onDestroy, tick } from 'svelte';
	import { agents } from '#lib/stores/agents.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';

	let { pid, runId }: { pid: number; runId: number } = $props();
	let dialog: HTMLDialogElement;
	let info = $state.raw<Investigation | null>(null);
	let agent = $state<CodingAgent>('codex');
	let error = $state('');
	let opening = $state(false);
	let mode = $state<'summary' | 'terminal'>('summary');
	let report = $state.raw<AgentReport | null>(null);
	let request = $state('');
	const names = { codex: 'Codex', claude: 'Claude Code' };

	function stop() {
		if (!request) return;
		void api.cancelSummary(request).catch((e) => app.error(e));
		request = '';
	}
	onDestroy(stop);

	async function summarize() {
		const id = crypto.randomUUID();
		request = id;
		void focusAction();
		error = '';
		try {
			const result = await api.summarizeRun(pid, runId, agent, id);
			if (request === id) report = result;
		} catch (e) {
			if (request === id) error = String(e);
		} finally {
			if (request === id) {
				request = '';
				void focusAction();
			}
		}
	}

	async function focusAction() {
		await tick();
		if (dialog?.open) dialog.querySelector<HTMLButtonElement>('footer .primary, footer button:only-child')?.focus();
	}

	async function review() {
		if (report) {
			dialog.showModal();
			return;
		}
		info = null;
		error = '';
		dialog.showModal();
		try {
			const details = await api.investigation(pid, runId);
			agent = agents.choose(details.clients) ?? 'codex';
			info = details;
		} catch (e) {
			error = String(e);
		}
	}

	async function openClient() {
		error = '';
		if (opening || !info?.clients.includes(agent)) return;
		opening = true;
		try {
			await api.handoffRun(pid, runId, agent);
			dialog.close();
			app.notify(inTauri ? 'Requested ' + names[agent] + ' in a terminal' : 'Browser demo only. No client launched.');
		} catch (e) {
			error = String(e);
		} finally {
			opening = false;
		}
	}
</script>

<button class="trigger" onclick={review}>Investigate with agent</button>
<dialog bind:this={dialog} onclose={stop} aria-labelledby="investigate-title" onkeydown={(e) => e.stopPropagation()}>
	<h2 id="investigate-title">Investigate run #{runId}</h2>
	{#if report}
		<p class="muted">{names[agent]} · AI summary · Verify against the run results</p>
		<p role="status">{report.summary}</p>
		<strong>Evidence</strong>
		<p>{report.evidence}</p>
		<strong>Suggested next step</strong>
		<p>{report.nextStep}</p>
	{:else if request}
		<p role="status">{names[agent]} is reviewing saved results…</p>
	{:else if info}
		{#if info.clients.length}
			<div class="choices">
				<label for="agent">Use</label>
				<select id="agent" bind:value={agent} disabled={opening}>
					{#each info.clients as client}
						<option value={client}>{names[client]}</option>
					{/each}
				</select>
				<select aria-label="Investigation mode" bind:value={mode} disabled={opening}>
					<option value="summary">Summary in Loupe</option>
					<option value="terminal">Interactive terminal</option>
				</select>
			</div>
			{#if mode === 'summary'}
				<p>Summarize this run, cite affected assets and suggest a local verification step.</p>
				<p>Loupe sends the run ID, status and up to 50 asset IDs, statuses and timings, failures first. No logs, SQL or project files are included.</p>
			{:else}
				<p class="mono muted">{info.project}</p>
				<p class="request">{info.prompt}</p>
				<p>{names[agent]} opens in {agent === 'codex' ? 'read-only' : 'plan'} mode with read-only access to saved run metadata. It can read project files and use its configured tools.</p>
			{/if}
			{#if inTauri}
				<p class="muted">Uses your {names[agent]} account and sends data to its provider. Usage charges may apply.</p>
			{:else}
				<p class="muted">Browser demo · No client will launch.</p>
			{/if}
		{:else}
			<p>Install Codex CLI or Claude Code on your PATH, sign in through the client and restart Loupe. Interactive mode on Linux also needs a terminal such as GNOME Terminal or xterm.</p>
		{/if}
	{:else if !error}
		<p role="status">Checking installed clients…</p>
	{/if}
	{#if error}<p role="alert">{error}</p>{/if}
	<footer>
		{#if report}
			<button onclick={() => { report = null; void tick().then(() => dialog?.querySelector('select')?.focus()); }}>New investigation</button>
			<button class="primary" onclick={() => dialog.close()}>Close</button>
		{:else}
			<button onclick={() => dialog.close()}>{request ? 'Stop investigation' : 'Cancel'}</button>
			{#if info?.clients.length && !request}
				{#if mode === 'summary'}
					<button class="primary" onclick={summarize}>Summarize run</button>
				{:else}
					<button class="primary" disabled={opening} onclick={openClient}>Open {names[agent]}</button>
				{/if}
			{/if}
		{/if}
	</footer>
</dialog>

<style>
	.trigger { margin-left: auto; }
	dialog {
		background: var(--surface);
		color: var(--text);
		border: 1px solid var(--border);
		border-radius: 12px;
		padding: 22px;
		width: min(510px, 90vw);
		line-height: 1.55;
		overflow-wrap: anywhere;
	}
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	h2 { margin: 0; }
	.choices, footer { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
	footer { justify-content: flex-end; margin-top: 20px; }
	.request { padding: 12px; background: var(--bg); border-left: 3px solid var(--accent); }
	[role="alert"] { color: var(--err); }
</style>
