<script lang="ts">
	import { onMount } from 'svelte';
	import { agents, clients, type Preferences } from '#lib/stores/agents.svelte.ts';
	import { inTauri, type CodingAgent } from '#lib/api.ts';

	let dialog: HTMLDialogElement;
	let section = $state<'clients' | 'context'>('clients');
	let draft = $state<Preferences>(structuredClone(agents.prefs));
	let error = $state('');
	const choices: CodingAgent[] = ['codex', 'claude'];
	onMount(() => {
		dialog.showModal();
		void agents.refresh();
	});

	function save() {
		for (const agent of choices) {
			const model = draft.models[agent].trim();
			if (model && !/^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,99}$/.test(model)) {
				section = 'clients';
				error = `Check the model ID for ${clients[agent]}.`;
				return;
			}
			draft.models[agent] = model;
		}
		try {
			agents.save($state.snapshot(draft));
			dialog.close();
		} catch { error = 'Could not save preferences on this device.'; }
	}
</script>

<dialog bind:this={dialog} onclose={() => agents.settingsOpen = false} onkeydown={e => e.stopPropagation()} aria-labelledby="settings-title">
	<div class="layout">
		<aside>
			<h1 id="settings-title">Settings</h1>
			<button class="ghost" class:active={section === 'clients'} aria-pressed={section === 'clients'} onclick={() => section = 'clients'}>AI clients</button>
			<button class="ghost" class:active={section === 'context'} aria-pressed={section === 'context'} onclick={() => section = 'context'}>SQL context</button>
			<small>Applies to all projects on this device</small>
		</aside>
		<section>
			{#if section === 'clients'}
				<header>
					<h2>AI clients</h2>
					<button class="small" onclick={() => agents.refresh()}>Check again</button>
				</header>
				<p>Choose the default for SQL drafts and run investigations. Loupe uses your client’s existing sign-in.</p>
				{#if !inTauri}<p class="demo">Browser demo · Client detection and responses are simulated.</p>{/if}
				{#each choices as id}
					<div class="client">
						<label class="choice">
							<input type="radio" name="client" value={id} bind:group={draft.preferred} />
							<strong>{clients[id]}</strong>
							<span class:found={agents.installed?.includes(id)}>{agents.error ? 'Unavailable' : !agents.installed ? 'Checking…' : agents.installed.includes(id) ? 'Detected' : 'Not found'}</span>
						</label>
						<label class="model">SQL model
							<input type="text" aria-label="{clients[id]} SQL model" bind:value={draft.models[id]} placeholder="Client default" maxlength="100" />
						</label>
					</div>
				{/each}
				{#if agents.error}<p role="alert">{agents.error}</p>{/if}
				<details>
					<summary>Install or sign in</summary>
					<p>Install Codex CLI or Claude Code on your PATH, then run <code>codex login</code> or <code>claude auth login</code> in Terminal. Restart Loupe after changing PATH. Detection checks the executable only.</p>
				</details>
			{:else}
				<h2>SQL context</h2>
				<p>Ask SQL searches the current project’s index locally. Review the matching assets before sending a question.</p>
				<h3>Included with each request</h3>
				<p>Your question, adapter, asset names and IDs, column names and types, and upstream dependencies. Larger projects use a ranked subset.</p>
				<label class="choice"><input type="checkbox" bind:checked={draft.descriptions} /> Include asset descriptions</label>
				<p>Descriptions can help explain business terms. Check them for sensitive information before sharing.</p>
				<h3>Kept out of the prompt</h3>
				<p>Editor contents, compiled SQL, warehouse rows, credentials, profiles and run logs. Review generated SQL before running it.</p>
			{/if}
		</section>
		<footer>
			{#if error}<span role="alert">{error}</span>{/if}
			<button onclick={() => dialog.close()}>Cancel</button>
			<button class="primary" onclick={save}>Save settings</button>
		</footer>
	</div>
</dialog>

<style>
	dialog { padding: 0; width: min(730px, 94vw); border-radius: 12px; color: var(--text); background: var(--surface); border: 1px solid var(--border); }
	dialog::backdrop { background: rgb(10 20 40 / 40%); }
	.layout { display: grid; grid-template-columns: 175px 1fr; grid-template-rows: minmax(0, 1fr) auto; height: min(530px, 86vh); }
	aside { grid-row: span 2; background: var(--bg); border-right: 1px solid var(--border); display: flex; flex-direction: column; padding: 22px 12px; gap: 5px; }
	h1 { margin: 0 8px 18px; font-size: 19px; }
	h2 { margin: 0; font-size: 17px; }
	h3 { font-size: var(--fs-13); margin: 24px 0 0; }
	aside button { text-align: left; padding: 8px 10px; }
	aside .active { background: var(--selected); color: var(--accent); font-weight: 600; }
	small { margin: auto 8px 0; color: var(--muted); line-height: 1.5; }
	section { padding: 24px 26px; overflow: auto; line-height: 1.5; }
	header, footer, label { display: flex; align-items: center; gap: 10px; }
	header, .model { justify-content: space-between; }
	.client { padding: 15px 0; border-top: 1px solid var(--border-subtle); }
	.choice span { margin-left: auto; color: var(--muted); font-size: var(--fs-12); }
	.choice .found { color: var(--ok); }
	.model { padding-left: 26px; margin-top: 10px; }
	.model input { width: 65%; }
	p, .model { color: var(--muted); }
	.demo, details { font-size: var(--fs-12); }
	summary { color: var(--accent); cursor: pointer; }
	footer { border-top: 1px solid var(--border); justify-content: flex-end; padding: 14px 26px; }
	[role="alert"] { color: var(--err); }
</style>
