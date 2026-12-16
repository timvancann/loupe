<script lang="ts">
	// Bottom bar: any dbt command, target, defer, env overrides, Run, and the drawer toggle (Cmd+J).
	import { page } from '$app/state';
	import { tick } from 'svelte';
	import { api, type Completions } from '#lib/api.ts';
	import { accept, complete, type Candidate, type Completion } from '#lib/complete.ts';
	import { typeTone } from '#lib/status.ts';
	import { keysText } from '#lib/keys.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import EnvPopover from '#lib/components/shell/EnvPopover.svelte';
	import { app } from '#lib/stores/app.svelte.ts';
	import { pickFolder } from '#lib/dialog.ts';
	import { progress } from '#lib/runState.ts';

	const d = $derived(app.detail);
	const live = $derived(app.runActive ? app.liveRun : null);
	const prog = $derived(live ? progress(live) : null);
	const pct = $derived(prog && prog.total ? Math.min(100, (prog.done / prog.total) * 100) : live ? 4 : 0);
	const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
	// Example command for the page you are on: the open model, seed or snapshot, else a generic hint.
	const placeholder = $derived.by(() => {
		const [type, , ...rest] = (page.params.uid ?? '').split('.');
		return ['model', 'seed', 'snapshot'].includes(type) && rest.length ? `build -s ${rest.at(-1)}` : 'build -s <selector>';
	});

	let inputEl: HTMLInputElement | null = null;
	function bind(el: HTMLInputElement) {
		app.commandEl = el;
		inputEl = el;
		return {
			destroy() {
				if (app.commandEl === el) app.commandEl = null;
			}
		};
	}

	// ---- completion: candidates fetched once per project and index version ----
	let data = $state.raw<Completions | null>(null);
	let dataKey = '';
	async function ensureData() {
		const key = `${app.projectId}:${app.version}`;
		if (app.projectId == null || key === dataKey) return;
		dataKey = key;
		try {
			data = await api.completions(app.projectId);
		} catch {
			data = null; // no manifest yet: commands and flags still complete
		}
	}
	let comp = $state.raw<Completion | null>(null);
	let active = $state(0);
	let listEl = $state<HTMLDivElement | null>(null);
	const open = $derived(!!comp && comp.items.length > 0);

	/** Recomputes the dropdown for the text and cursor; hides it when the only fit is already typed. */
	async function refresh() {
		await ensureData();
		if (!inputEl) return;
		const text = app.commandText;
		const c = complete(text, inputEl.selectionStart ?? text.length, data ?? undefined);
		const typed = text.slice(c.start, c.end);
		comp = c.items.length === 1 && c.items[0].insert === typed ? null : c;
		active = 0;
	}

	async function pick(c: Candidate) {
		if (!comp || !inputEl) return;
		const r = accept(app.commandText, comp, c);
		app.commandText = r.text;
		await tick();
		inputEl.setSelectionRange(r.cursor, r.cursor);
		inputEl.focus();
		await refresh();
	}

	$effect(() => {
		void active;
		listEl?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
	});

	// ---- history: Up on an empty bar walks back through this project's commands ----
	let history: string[] = [];
	let historyAt = -1;
	async function loadHistory() {
		if (app.projectId == null) return;
		const runs = await api.listRuns(app.projectId).catch(() => []);
		history = [...new Set(runs.map((r) => r.command).filter((c) => !c.endsWith('(outside loupe)')))];
	}
	async function walkHistory(step: number) {
		if (historyAt < 0) await loadHistory();
		const next = historyAt + step;
		if (next < -1 || next >= history.length) return;
		historyAt = next;
		app.commandText = next < 0 ? '' : history[next];
	}

	function onkeydown(e: KeyboardEvent) {
		if (open && comp) {
			const sel = comp.items[active];
			if (e.key === 'ArrowDown') return (e.preventDefault(), (active = (active + 1) % comp.items.length));
			if (e.key === 'ArrowUp') return (e.preventDefault(), (active = (active - 1 + comp.items.length) % comp.items.length));
			if (e.key === 'Escape') return (e.preventDefault(), (comp = null));
			if (e.key === 'Tab') return (e.preventDefault(), pick(sel));
			// Enter accepts a suggestion that changes the text; on what's already typed it runs.
			if (e.key === 'Enter' && sel.insert !== app.commandText.slice(comp.start, comp.end)) return (e.preventDefault(), pick(sel));
		}
		if (e.key === ' ' && e.ctrlKey) return (e.preventDefault(), refresh());
		if (e.key === 'ArrowUp' && (!app.commandText || historyAt >= 0)) return (e.preventDefault(), walkHistory(1));
		if (e.key === 'ArrowDown' && historyAt >= 0) return (e.preventDefault(), walkHistory(-1));
		if (e.key === 'Enter') submit();
		if (e.key === 'Escape') (e.currentTarget as HTMLInputElement).blur();
	}

	const GLYPH: Record<string, string> = { command: '>', flag: '-', method: ':', tag: '#', path: '/', package: '{}', value: '=', selector: '*', target: '@' };

	async function submit() {
		if (!app.commandText.trim()) return;
		comp = null;
		historyAt = -1;
		await app.run(app.commandText);
	}

	async function setTarget(e: Event) {
		const v = (e.currentTarget as HTMLSelectElement).value;
		if (app.projectId == null) return;
		try {
			await api.setTarget(app.projectId, v || null);
			await app.refreshProject();
		} catch (err) {
			app.error(err);
		}
	}

	async function toggleDefer() {
		if (app.projectId == null || !d) return;
		let path = d.deferPath;
		if (!path) {
			path = await pickFolder(`${d.project.path}/prod-artifacts`);
			if (!path) return;
		}
		try {
			await api.setDefer(app.projectId, path, !d.deferEnabled);
			// the mock does not persist settings; reflect the change locally either way
			app.detail = { ...d, deferPath: path, deferEnabled: !d.deferEnabled };
		} catch (err) {
			app.error(err);
		}
	}
</script>

<footer>
	{#if live}<div class="progress" style:width="{pct}%"></div>{/if}
	<label class="cmd">
		{#if open && comp}
			<div class="suggest" role="listbox" id="cmd-suggest" bind:this={listEl}>
				{#each comp.items as c, i (c.kind + c.insert)}
					<div
						class="opt"
						role="option"
						tabindex="-1"
						aria-selected={i === active}
						onmousedown={(e) => (e.preventDefault(), pick(c))}
						onmousemove={() => (active = i)}
					>
						{#if GLYPH[c.kind]}
							<span class="glyph mono">{GLYPH[c.kind]}</span>
						{:else}
							<span class="glyph" style:color="var(--{typeTone(c.kind)})"><TypeGlyph type={c.kind} /></span>
						{/if}
						<span class="mono ellipsis label">{c.label}</span>
						<span class="muted kind">{c.kind}</span>
						{#if c.detail}<span class="muted mono ellipsis detail">{c.detail}</span>{/if}
					</div>
				{/each}
			</div>
		{/if}
		<span class="mono muted">dbt</span>
		<input
			class="mono"
			type="text"
			{placeholder}
			bind:value={app.commandText}
			use:bind
			spellcheck="false"
			autocomplete="off"
			aria-label="dbt command"
			role="combobox"
			aria-expanded={open}
			aria-controls="cmd-suggest"
			aria-autocomplete="list"
			oninput={() => ((historyAt = -1), refresh())}
			onblur={() => (comp = null)}
			{onkeydown}
		/>
		<kbd class="hint">{isMac ? 'Cmd' : 'Ctrl'} E</kbd>
	</label>
	<label class="target">
		<span class="muted">target</span>
		<select value={d?.target ?? ''} onchange={setTarget} disabled={!d}>
			<option value="">{d?.defaultTarget ? `${d.defaultTarget} (default)` : 'default'}</option>
			{#each d?.targets ?? [] as t (t)}
				{#if t !== d?.defaultTarget}<option value={t}>{t}</option>{/if}
			{/each}
		</select>
	</label>
	<button
		class="defer"
		class:on={d?.deferEnabled}
		aria-pressed={!!d?.deferEnabled}
		onclick={toggleDefer}
		title={d?.deferPath ? `Defer to ${d.deferPath}` : 'Pick a folder with a production manifest.json'}
	>
		<span class="box" aria-hidden="true">{#if d?.deferEnabled}<svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 4l2 2 4-4.5" fill="none" stroke="currentColor" stroke-width="1.6" /></svg>{/if}</span>
		defer
	</button>
	<EnvPopover />
	<button class="primary" onclick={submit} disabled={!app.dbtReady || !app.commandText.trim()}>{live ? 'Queue' : 'Run'}</button>
	<button class="ghost hist" onclick={() => (app.drawerOpen = !app.drawerOpen)} aria-expanded={app.drawerOpen} title="Live drawer ({keysText('toggle-live')})">
		Live
		<svg width="10" height="10" viewBox="0 0 10 10" class:flip={app.drawerOpen}><path d="M2 6.5l3-3 3 3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
	</button>
</footer>

<style>
	footer {
		position: relative;
		height: var(--bar-h);
		flex: none;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 8px;
		border-top: 1px solid var(--border);
		background: var(--surface);
	}
	.progress {
		position: absolute;
		top: -1px;
		left: 0;
		height: 2px;
		background: var(--accent);
		transition: width 0.2s;
	}
	.suggest {
		position: absolute;
		left: -1px;
		right: -1px;
		bottom: calc(100% + 4px);
		max-height: calc(24px * 10 + 8px);
		overflow-y: auto;
		padding: 4px 0;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		box-shadow: var(--shadow, 0 4px 16px rgb(0 0 0 / 0.15));
		z-index: 20;
	}
	.opt {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 24px;
		padding: 0 8px;
		cursor: default;
	}
	.opt[aria-selected='true'] {
		background: var(--raised);
	}
	.glyph {
		flex: none;
		width: 14px;
		display: inline-flex;
		justify-content: center;
		color: var(--muted);
		font-size: var(--fs-12);
	}
	.label {
		flex: 0 1 auto;
		min-width: 0;
	}
	.kind {
		flex: none;
		font-size: var(--fs-12);
	}
	.detail {
		flex: 1;
		min-width: 0;
		text-align: right;
		font-size: var(--fs-12);
	}
	.cmd {
		position: relative;
		flex: 1;
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		height: 26px;
		padding: 0 6px 0 8px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--bg);
	}
	.cmd:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: -1px;
	}
	.cmd input {
		flex: 1;
		border: none;
		background: none;
		outline: none;
		height: 24px;
		padding: 0;
		min-width: 0;
	}
	.hint {
		flex: none;
	}
	.target {
		display: flex;
		align-items: center;
		gap: 6px;
		flex: none;
	}
	.defer {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--muted);
	}
	.defer.on {
		color: var(--text);
		font-weight: 600;
		background: var(--raised);
	}
	.box {
		width: 12px;
		height: 12px;
		border: 1px solid var(--muted);
		border-radius: 2px;
		display: grid;
		place-items: center;
	}
	.hist {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--muted);
	}
	.flip {
		transform: rotate(180deg);
	}
	@media (max-width: 960px) {
		.hint {
			display: none;
		}
	}
</style>
