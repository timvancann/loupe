<script lang="ts">
	// Cmd+K or "/": search nodes, columns, descriptions, tests, macros and runs (#12 or command
	// text). A leading ">" switches to command mode (any dbt command, plus recent ones). An empty
	// query shows the last pages visited, then every command with its keys (ruling 9).
	import { goto } from '$app/navigation';
	import { api, type SearchHit } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { matchesRunSources } from '#lib/sources.ts';
	import { insightsHref, lineageHref, changesHref, healthHref, homeHref, macroHref, nodeHref, runHref, runsHref, sqlHref, testHref } from '#lib/paths.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import { loadRecent } from '#lib/recent.ts';
	import { bindingKeys, paletteBindings, type Action } from '#lib/keys.ts';
	import { runAction } from '#lib/actions.ts';
	import { dismissPopovers } from '#lib/dismiss.ts';
	import { formatAge } from '#lib/format.ts';
	import { nodeGlyph } from '#lib/status.ts';
	import ChangeBadge from '#lib/components/ChangeBadge.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import { nodeMenu, openNodeMenuAt } from '#lib/contextMenu.svelte.ts';

	type Row =
		| { kind: 'hit'; hit: SearchHit }
		| { kind: 'cmd'; command: string; recent: boolean }
		| { kind: 'nav'; label: string; href: string; matches?: (q: string) => boolean; hint?: string; recent?: boolean }
		| { kind: 'key'; label: string; keys: string[][]; action: Action }
		| { kind: 'action'; label: string; hint: string; disabled: boolean; run: () => void };

	const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
	// Cancel only while something runs
	const keyRows: Row[] = $derived(
		paletteBindings()
			.filter((b) => b.id !== 'cancel-run' || app.runActive)
			.map((b) => ({ kind: 'key', label: b.label, keys: bindingKeys(b, isMac), action: b.action as Action }))
	);
	// a full overlay: no popover stays open on top of it
	app.switcherOpen = false;
	dismissPopovers();
	// the page you're on isn't a place to go back to
	const recentRows: Row[] = app.projectId != null ? loadRecent(app.projectId).filter((p) => p.href !== location.pathname).map((p) => ({ kind: 'nav', label: p.label, href: p.href, hint: p.trail, recent: true })) : [];
	const treeName = (uid: string) => app.tree.find((t) => t.uniqueId === uid)?.name ?? uid.split('.').pop() ?? uid;
	/** a resource's type and stored status, for its status glyph beside the type (as runs have) */
	const statusOf = (uid: string | null) => {
		const t = uid ? app.tree.find((x) => x.uniqueId === uid) : undefined;
		return t?.status ? { status: t.status, resourceType: t.resourceType } : null;
	};
	/** the node a recent page is about, from its /node/<unique id> path */
	const nodeIdOf = (href: string) => {
		const m = /\/node\/([^/?#]+)/.exec(href);
		return m ? decodeURIComponent(m[1]) : null;
	};

	async function buildImpacted() {
		if (pid == null) return;
		await app.buildChanges(pid, 'impacted');
	}

	/** Pages and actions: all of them on an empty query, the matching ones above search hits. */
	const commands: Row[] = $derived.by(() => {
		if (pid == null) return [];
		const sum = changes.summary(pid);
		const ready = changes.ready(pid);
		const busy = !!app.starting[pid] || !!app.changeBuild(pid);
		return [
			{ kind: 'nav', label: 'Overview', href: homeHref(pid) },
			{ kind: 'nav', label: 'Runs', href: runsHref(pid) },
			{ kind: 'nav', label: 'Run sources', href: runsHref(pid) + '?sources=open', hint: 'Import runs from local or mounted cloud folders', matches: matchesRunSources },
			{ kind: 'nav', label: 'Run insights', href: insightsHref(pid) },
			{ kind: 'nav', label: 'Lineage', href: lineageHref(pid) },
			{ kind: 'nav', label: 'Project environment', href: homeHref(pid) + '#environment', hint: 'uv and dbt executable', matches: (q) => ['uv', 'dbt version', 'dbt path', 'settings'].includes(q) },
			{ kind: 'nav', label: 'SQL console', href: sqlHref(pid) },
			{ kind: 'nav', label: 'Changes', href: changesHref(pid) },
			{ kind: 'nav', label: 'Health', href: healthHref(pid) },
			{
				kind: 'action',
				label: 'Build impacted',
				hint: busy ? 'build in progress' : ready && sum ? `${sum.changed} changed, ${sum.downstream} downstream` : 'open Changes first',
				disabled: busy || !ready || !app.dbtReady,
				run: buildImpacted
			},
			{ kind: 'nav', label: 'Run health check', href: healthHref(pid) },
			{ kind: 'nav', label: 'All projects', href: '/' }
		];
	});

	let query = $state(app.paletteQuery);
	let hits = $state.raw<SearchHit[]>([]);
	let recent = $state.raw<string[]>([]);
	let active = $state(0);
	let listEl: HTMLElement | undefined = $state();

	const pid = app.projectId;
	const commandMode = $derived(query.startsWith('>'));
	const cmdText = $derived(query.slice(1).trim().replace(/^dbt\s+/, ''));

	const rows: Row[] = $derived.by(() => {
		if (pid == null) return [];
		if (commandMode) {
			const out: Row[] = cmdText ? [{ kind: 'cmd', command: cmdText, recent: false }] : [];
			for (const c of recent) if (c !== cmdText && c.includes(cmdText)) out.push({ kind: 'cmd', command: c, recent: true });
			return out;
		}
		const q = query.trim().toLowerCase();
		if (!q) return [...recentRows, ...keyRows, ...commands];
		const matching = [...keyRows, ...commands].filter((c) => (c.kind === 'nav' || c.kind === 'action' || c.kind === 'key') && (c.label.toLowerCase().includes(q) || (c.kind === 'nav' && c.matches?.(q))));
		return [...matching, ...hits.map((hit): Row => ({ kind: 'hit', hit }))];
	});
	/** Where the empty list's sections start, for their headings. */
	const sectionAt = $derived.by(() => {
		const m = new Map<number, string>();
		if (query.trim() || commandMode) return m;
		if (recentRows.length) m.set(0, 'Recent');
		m.set(recentRows.length, 'Commands');
		m.set(recentRows.length + keyRows.length, 'Go to');
		return m;
	});

	let timer: ReturnType<typeof setTimeout> | undefined;
	let token = 0;
	$effect(() => {
		const q = query.trim();
		clearTimeout(timer);
		if (pid == null || !q || q.startsWith('>')) return;
		const my = ++token;
		timer = setTimeout(async () => {
			try {
				const r = await api.search(pid, q);
				if (my === token) {
					hits = r;
					active = 0;
				}
			} catch (e) {
				app.error(e);
			}
		}, 60);
	});

	$effect(() => {
		if (commandMode && pid != null && !recent.length)
			api.listRuns(pid).then((runs) => (recent = [...new Set(runs.map((r) => r.command))].slice(0, 8)));
	});

	$effect(() => {
		void rows;
		if (active >= rows.length) active = Math.max(0, rows.length - 1);
	});

	$effect(() => {
		listEl?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: 'nearest' });
	});

	function close() {
		app.paletteOpen = false;
	}

	/** The node a row's context menu acts on: resource hits only, not runs, macros or tests. */
	function menuHit(r: Row | undefined): SearchHit | null {
		return r?.kind === 'hit' && !['run', 'macro', 'test', 'unit_test'].includes(r.hit.resourceType) ? r.hit : null;
	}

	/** Runs open their page, macros theirs, tests the Tests section of the node they check with
	 * that test open (as /node/<test> does), column hits the Columns tab. */
	function hitHref(pid: number, h: SearchHit): string {
		if (h.resourceType === 'run' && h.runId != null) return runHref(pid, h.runId);
		if (h.resourceType === 'macro') return macroHref(pid, h.uniqueId);
		if ((h.resourceType === 'test' || h.resourceType === 'unit_test') && h.parent) return testHref(pid, h.parent, h.uniqueId);
		return nodeHref(pid, h.uniqueId, h.matched === 'column' ? 'columns' : undefined);
	}

	function choose(r: Row | undefined) {
		if (!r || pid == null || (r.kind === 'action' && r.disabled)) return;
		close();
		if (r.kind === 'hit') goto(hitHref(pid, r.hit));
		else if (r.kind === 'nav') goto(r.href);
		else if (r.kind === 'key') runAction(r.action);
		else if (r.kind === 'action') r.run();
		else app.run(r.command);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') active = Math.min(rows.length - 1, active + 1);
		else if (e.key === 'ArrowUp') active = Math.max(0, active - 1);
		else if (e.key === 'Enter') choose(rows[active]);
		else if (e.key === 'Escape') close();
		else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
			const h = menuHit(rows[active]);
			const el = listEl?.querySelector(`[data-i="${active}"]`);
			if (!h || !el) return;
			openNodeMenuAt(el.getBoundingClientRect(), h);
		} else return;
		e.preventDefault();
		e.stopPropagation();
	}

	function autofocus(el: HTMLInputElement) {
		el.focus();
		el.setSelectionRange(el.value.length, el.value.length);
	}
</script>

<div class="backdrop" role="presentation" onclick={close}></div>
<div class="palette" role="dialog" aria-label="Search">
	<input
		type="text"
		bind:value={query}
		{onkeydown}
		use:autofocus
		placeholder={commandMode ? 'dbt command, e.g. build -s <selector>' : 'Search resources, runs (#12), pages and actions. Type > for a dbt command'}
		spellcheck="false"
		autocomplete="off"
		class:mono={commandMode}
	/>
	<div class="list" bind:this={listEl} role="listbox">
		{#each rows as r, i (i)}
			{#if sectionAt.has(i)}<div class="section muted" role="presentation">{sectionAt.get(i)}</div>{/if}
			<button class="row" class:on={i === active} data-i={i} role="option" aria-selected={i === active} onclick={() => choose(r)} onmousemove={() => (active = i)} use:nodeMenu={menuHit(r)}>
				{#if r.kind === 'hit' && r.hit.resourceType === 'run'}
					<StatusGlyph status={r.hit.snippet} />
					<span class="name num">{r.hit.name}</span>
					<span class="path mono ellipsis">dbt {r.hit.path}</span>
					<span class="muted tag end num">{r.hit.startedAt ? formatAge(r.hit.startedAt, app.now) : 'queued'}</span>
				{:else if r.kind === 'hit'}
					<TypeGlyph type={r.hit.resourceType} live={app.liveStatus(r.hit.uniqueId)} />
					{@const st = statusOf(r.hit.uniqueId)}
					{#if st && !app.liveStatus(r.hit.uniqueId)}<StatusGlyph status={nodeGlyph(st.status, st.resourceType)} />{/if}
					<span class="name">{r.hit.name}</span>
					{@const b = changes.badge(pid, r.hit.uniqueId)}
					{#if b}<ChangeBadge change={b.change} base={b.base} />{/if}
					<span class="path muted ellipsis">{r.hit.parent ? `test on ${treeName(r.hit.parent)}${r.hit.column ? `.${r.hit.column}` : ''}` : (r.hit.path ?? r.hit.resourceType)}</span>
					{#if r.hit.matched !== 'name'}
						<span class="snip ellipsis">
							<span class="muted">{r.hit.matched}</span>
							<span class="mono">{r.hit.column ?? r.hit.snippet ?? ''}</span>
						</span>
					{/if}
				{:else if r.kind === 'cmd'}
					<span class="muted tag">{r.recent ? 'Recent' : 'Run'}</span>
					<span class="mono name">dbt {r.command}</span>
				{:else if r.kind === 'action'}
					<span class="muted tag">Action</span>
					<span class="name" class:muted={r.disabled}>{r.label}</span>
					<span class="path muted ellipsis">{r.hint}</span>
				{:else if r.kind === 'key'}
					<span class="name">{r.label}</span>
					<span class="keys">
						{#each r.keys as ks, j (j)}{#if j > 0}<span class="muted">or</span>{/if}{#each ks as k, x (x)}<kbd>{k}</kbd>{/each}{/each}
					</span>
				{:else}
					{@const st = r.recent ? statusOf(nodeIdOf(r.href)) : null}
					{#if st}<TypeGlyph type={st.resourceType} /><StatusGlyph status={nodeGlyph(st.status, st.resourceType)} />{/if}
					<span class="name">{r.label}</span>
					{#if r.hint}<span class="path muted ellipsis">{r.hint}</span>{/if}
				{/if}
			</button>
		{:else}
			<div class="empty">{commandMode ? 'Type a dbt command and press Enter' : 'No matches'}</div>
		{/each}
	</div>
</div>

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.12);
		z-index: 40;
	}
	.palette {
		position: fixed;
		top: 72px;
		left: 50%;
		transform: translateX(-50%);
		width: min(560px, calc(100vw - 32px));
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 41;
		display: flex;
		flex-direction: column;
	}
	input {
		height: 40px !important;
		border: none !important;
		border-bottom: 1px solid var(--border) !important;
		border-radius: var(--radius) var(--radius) 0 0 !important;
		padding: 0 12px !important;
		font-size: var(--fs-13);
		outline: none;
	}
	input.mono {
		font-size: var(--fs-13);
	}
	.list {
		max-height: 360px;
		overflow-y: auto;
		padding: 4px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		height: var(--row);
		border: none;
		background: none;
		text-align: left;
		padding: 0 8px;
	}
	.row.on {
		background: var(--selected);
		box-shadow: inset 3px 0 var(--accent);
	}
	.name {
		flex: none;
		max-width: 50%;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.path {
		flex: 1;
		font-size: var(--fs-12);
	}
	.snip {
		flex: none;
		max-width: 40%;
		display: flex;
		gap: 4px;
		align-items: baseline;
	}
	.tag {
		width: 44px;
		font-size: var(--fs-12);
	}
	.tag.end {
		width: auto;
		flex: none;
	}
	.section {
		font-size: var(--fs-11);
		padding: 8px 8px 2px;
	}
	.keys {
		margin-left: auto;
		flex: none;
		display: flex;
		gap: 3px;
		align-items: center;
		font-size: var(--fs-11);
	}
</style>
