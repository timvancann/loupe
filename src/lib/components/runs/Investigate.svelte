<script lang="ts">
	import { api, inTauri, type CodingAgent, type Investigation } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';

	let { pid, runId }: { pid: number; runId: number } = $props();
	let dialog: HTMLDialogElement;
	let info = $state.raw<Investigation | null>(null);
	let agent = $state<CodingAgent>('codex');
	let error = $state('');
	let opening = $state(false);
	const names = { codex: 'Codex', claude: 'Claude Code' };

	async function review() {
		info = null;
		error = '';
		dialog.showModal();
		try {
			const details = await api.investigation(pid, runId);
			agent = details.clients[0] ?? 'codex';
			info = details;
		} catch (e) {
			error = String(e);
		}
	}

	async function openClient() {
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
<dialog bind:this={dialog} aria-labelledby="investigate-title" onkeydown={(e) => e.stopPropagation()}>
	<h2 id="investigate-title">Investigate run #{runId}</h2>
	{#if info}
		<p class="mono muted">{info.project}</p>
		{#if info.clients.length}
			<label>Open in
				<select bind:value={agent} disabled={opening}>
					{#each info.clients as client}
						<option value={client}>{names[client]}</option>
					{/each}
				</select>
			</label>
			<p class="request">{info.prompt}</p>
			<p>Loupe shares read-only access to this project’s saved run IDs, sources, asset names, statuses and timings. Raw logs, SQL and credentials are excluded.</p>
			<p>{names[agent]} opens in {agent === 'codex' ? 'read-only' : 'plan'} mode with its own sign-in and permissions. It can read project files and send data to its provider.</p>
			{#if !inTauri}<p class="muted">Browser demo · No client will launch.</p>{/if}
		{:else}
			<p>Install Codex CLI or Claude Code on your PATH, sign in through the client and restart Loupe. On Linux, also install a supported terminal such as GNOME Terminal or xterm.</p>
		{/if}
	{:else if !error}
		<p role="status">Checking installed clients…</p>
	{/if}
	{#if error}<p role="alert">{error}</p>{/if}
	<footer>
		<button onclick={() => dialog.close()}>Cancel</button>
		{#if info?.clients.length}
			<button class="primary" disabled={opening} onclick={openClient}>Open {names[agent]}</button>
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
	label, footer { display: flex; align-items: center; gap: 10px; }
	footer { justify-content: flex-end; margin-top: 20px; }
	.request { padding: 12px; background: var(--bg); border-left: 3px solid var(--accent); }
	[role="alert"] { color: var(--err); }
</style>
