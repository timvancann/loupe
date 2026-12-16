<script lang="ts">
	// The env button in the command bar: the variables the project reads with env_var(), where
	// each value comes from, and loupe's per-project overrides. Overrides go to every dbt command
	// loupe starts and never into .env. Secret-looking names show a value only on Reveal.
	import { api, type EnvState, type EnvVar } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { onDismiss } from '#lib/dismiss.ts';
	import { filterVars, sourceLabel, underOverride, validEnvName } from '#lib/env.ts';

	let open = $state(false);
	$effect(() => onDismiss(() => (open = false)));
	let st = $state.raw<EnvState | null>(null);
	let query = $state('');
	/** the variable being edited and its draft */
	let editing = $state<string | null>(null);
	let draft = $state('');
	let error = $state<string | null>(null);
	/** values shown by Reveal, until the popover closes */
	let revealed = $state<Record<string, string | null>>({});
	let newName = $state('');
	let newValue = $state('');

	const pid = $derived(app.projectId);
	const vars = $derived(st ? filterVars(st.vars, query) : []);

	async function load() {
		const id = pid;
		if (id == null) return;
		try {
			const s = await api.getEnv(id);
			if (id === pid) st = s;
		} catch {
			st = null;
		}
	}

	// the count on the button follows the project
	$effect(() => {
		void pid;
		st = null;
		load();
	});

	function toggle() {
		open = !open;
		if (open) load();
		else close();
	}

	function close() {
		open = false;
		editing = null;
		error = null;
		revealed = {};
	}

	function edit(v: EnvVar) {
		error = null;
		editing = v.name;
		draft = v.secret ? '' : (v.value ?? '');
	}

	async function save(name: string, value: string | null) {
		if (pid == null) return;
		try {
			st = await api.setEnvOverride(pid, name, value);
			app.environmentRevision++;
			await app.refreshProject();
			editing = null;
			error = null;
			delete revealed[name];
			app.notify(value == null ? `Reset ${name}; dbt re-parses` : `Overrode ${name}; dbt re-parses`);
		} catch (e) {
			error = typeof e === 'string' ? e : String(e);
		}
	}

	async function add() {
		if (!validEnvName(newName)) return;
		await save(newName.trim(), newValue);
		if (!error) {
			newName = '';
			newValue = '';
		}
	}

	async function reveal(name: string) {
		if (pid == null) return;
		if (name in revealed) {
			delete revealed[name];
			return;
		}
		try {
			revealed[name] = await api.revealEnvVar(pid, name);
		} catch (e) {
			app.error(e);
		}
	}

	function onkeydown(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		if (editing) editing = null;
		else close();
		e.preventDefault();
		e.stopPropagation();
	}

	function editKey(e: KeyboardEvent, name: string) {
		if (e.key === 'Enter') {
			e.preventDefault();
			save(name, draft);
		}
	}

	function focus(el: HTMLInputElement) {
		el.focus();
		el.select();
	}
</script>

<svelte:window {onkeydown} />

<div class="wrap">
	<button
		class="envbtn"
		class:on={!!st?.overrides}
		aria-expanded={open}
		onclick={toggle}
		disabled={pid == null}
		title={st?.overrides ? `${st.overrides} environment ${st.overrides === 1 ? 'variable' : 'variables'} overridden for this project` : 'Environment variables'}
	>
		Variables{#if st?.overrides}<span class="num">&nbsp;({st.overrides})</span>{/if}
	</button>
	{#if open}
		<div class="backdrop" role="presentation" onclick={close}></div>
		<div class="pop" role="dialog" aria-label="Environment variables">
			<p class="muted intro">
				Variables this project reads with <span class="mono">env_var()</span>. An override applies to every dbt command loupe starts for this project{#if st?.dotenvPath}; <span class="mono" title={st.dotenvPath}>.env</span> stays as it is{/if}.
			</p>
			{#if st && st.vars.length > 8}
				<input class="filter" type="search" placeholder="Filter" bind:value={query} spellcheck="false" aria-label="Filter variables" />
			{/if}
			<div class="list">
				{#if !st}
					<p class="muted">Reading the project</p>
				{:else if !st.vars.length}
					<p class="muted">This project reads no environment variables.</p>
				{/if}
				{#each vars as v (v.name)}
					{@const shown = v.name in revealed ? revealed[v.name] : v.value}
					<div class="var" class:ov={v.source === 'override'}>
						<div class="line">
							<span class="mono name ellipsis" title={v.files.length ? `Read in ${v.files.join(', ')}${v.uses > v.files.length ? ' and more' : ''}` : 'Not read by the project any more'}>{v.name}</span>
							<span class="src muted">{sourceLabel(v.source)}</span>
							{#if v.source === 'override'}
								<button class="ghost act" onclick={() => save(v.name, null)} title="Remove the override">Reset</button>
							{/if}
							<button class="ghost act" onclick={() => edit(v)}>{v.source === 'override' ? 'Edit' : 'Override'}</button>
						</div>
						{#if editing === v.name}
							<div class="edit">
								<input class="mono" use:focus bind:value={draft} onkeydown={(e) => editKey(e, v.name)} spellcheck="false" autocomplete="off" type={v.secret ? 'password' : 'text'} aria-label="Value for {v.name}" placeholder={v.secret ? 'new value' : ''} />
								<button class="primary" onclick={() => save(v.name, draft)}>Save</button>
								<button class="ghost" onclick={() => (editing = null)}>Cancel</button>
							</div>
						{:else}
							<div class="value">
								{#if v.secret && !(v.name in revealed)}
									<span class="muted">{v.source === 'unset' ? 'unset' : 'hidden'}</span>
									{#if v.source !== 'unset'}<button class="ghost link" onclick={() => reveal(v.name)}>Reveal</button>{/if}
								{:else if shown == null}
									<span class="muted">unset{#if v.fallback}, so dbt uses <span class="mono">{v.fallback}</span>{/if}</span>
								{:else}
									<span class="mono val" title={shown}>{shown}</span>
									{#if v.secret}<button class="ghost link" onclick={() => reveal(v.name)}>Hide</button>{/if}
								{/if}
								{#if v.source === 'override'}<span class="muted was">{underOverride(v)}</span>{/if}
								{#if !v.uses}<span class="muted was">not read by the project</span>{/if}
							</div>
						{/if}
					</div>
				{/each}
			</div>
			<div class="add">
				<input class="mono" bind:value={newName} placeholder="OTHER_VARIABLE" spellcheck="false" autocomplete="off" aria-label="Variable name" />
				<input class="mono" bind:value={newValue} placeholder="value" spellcheck="false" autocomplete="off" aria-label="Value" onkeydown={(e) => e.key === 'Enter' && add()} />
				<button onclick={add} disabled={!validEnvName(newName)}>Override</button>
			</div>
			{#if error}<p class="err">{error}</p>{/if}
		</div>
	{/if}
</div>

<style>
	.wrap {
		position: relative;
	}
	.envbtn {
		color: var(--muted);
	}
	.envbtn.on {
		color: var(--text);
		font-weight: 600;
		background: var(--raised);
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 30;
	}
	.pop {
		position: absolute;
		right: 0;
		bottom: 34px;
		width: min(560px, calc(100vw - 32px));
		max-height: min(560px, calc(100vh - 120px));
		padding: 8px 12px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 31;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	p {
		margin: 0;
		font-size: var(--fs-12);
	}
	.filter {
		width: 100%;
	}
	.list {
		flex: 1;
		min-height: 0;
		overflow: auto;
		display: flex;
		flex-direction: column;
	}
	.var {
		border-top: 1px solid var(--border);
		padding: 6px 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}
	.line,
	.value,
	.edit {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.name {
		flex: 1;
		font-weight: 600;
	}
	.ov .src {
		color: var(--text);
		font-weight: 600;
	}
	.src {
		font-size: var(--fs-12);
		white-space: nowrap;
	}
	.act {
		height: 22px;
		padding: 0 6px;
		font-size: var(--fs-12);
	}
	.value {
		font-size: var(--fs-12);
	}
	.val {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.was {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.link {
		height: auto;
		padding: 0 2px;
		font-size: var(--fs-12);
		text-decoration: underline;
	}
	.edit input {
		flex: 1;
		min-width: 0;
	}
	.add {
		display: flex;
		gap: 8px;
		border-top: 1px solid var(--border);
		padding-top: 8px;
	}
	.add input {
		flex: 1;
		min-width: 0;
	}
	.err {
		color: var(--err);
		overflow-wrap: anywhere;
	}
</style>
