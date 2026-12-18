<script lang="ts" module>
	import { SvelteSet as PanelSet } from 'svelte/reactivity';

	/** Open Compare panels per project; module scope, so they survive leaving the page. */
	const panels = new Map<number, PanelSet<string>>();
	function openPanels(pid: number): PanelSet<string> {
		let s = panels.get(pid);
		if (!s) panels.set(pid, (s = new PanelSet<string>()));
		return s;
	}
</script>

<script lang="ts">
	// Changes (changes spec §2): what changed against a base, what it affects, and building
	// exactly that slice. Keys: 1 to 4 base, r refresh, b / B build, c copy selector, l lineage.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { tick, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import { api, SHOW_CANCELLED, type BuildWhich, type ChangeBaseKind, type ChangesState, type DiffNode, type DiffResults, type DrillWhat } from '#lib/api.ts';
	import { COMPARE_CONFIRM_ABOVE, comparable, compareNeedsProd, compareOffered, comparing, unsupportedNote, type CompareView } from '#lib/compare.ts';
	import { sqlHref } from '#lib/paths.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { isTypingTarget } from '#lib/keys.ts';
	import {
		BASE_KINDS, buildableRoots, chipCounts, chipText, CONFIRM_MS, lineageHref, needsConfirm, PROD_WARN_SECS, selectorOf, type Chip
	} from '#lib/changes.ts';
	import { formatAge } from '#lib/format.ts';
	import { runHref } from '#lib/paths.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import BuildPlan from '#lib/components/changes/BuildPlan.svelte';
	import { defaultBuild, recommendation } from '#lib/buildPlan.ts';
	import ChangeList from '#lib/components/changes/ChangeList.svelte';
	import ChangesHelp from '#lib/components/changes/ChangesHelp.svelte';
	import DiffPanel from '#lib/components/changes/DiffPanel.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	const pid = $derived(Number(page.params.id));
	let st = $state.raw<ChangesState | null>(null);
	let chip = $state<Chip | null>(null);
	const openDepths = new SvelteSet<number>([1]);
	let filesOpen = $state(false);
	/** the recompute was triggered by a manifest reload (a save) */
	let afterSave = $state(false);
	let confirming = $state<BuildWhich | null>(null);
	/** the file whose diff is open beside the list */
	let diffPath = $state<string | null>(null);
	let confirmTimer: ReturnType<typeof setTimeout> | undefined;

	$effect(() => {
		app.crumbs = [];
	});
	// badges, the palette and the home line read the set from the store
	$effect(() => {
		if (st) changes.update(untrack(() => pid), st);
	});

	// Load on mount and follow changes-updated; a stale set is recomputed only while mounted.
	$effect(() => {
		const id = pid;
		let alive = true;
		let unlisten: (() => void) | undefined;
		api
			.onChangesUpdated((u) => {
				if (!alive || u.projectId !== id) return;
				st = u.state;
				if (u.state.stale && u.state.state !== 'computing' && u.state.state !== 'waiting') {
					afterSave = true;
					load(id, false);
				}
				if (u.state.state === 'ready' || u.state.state === 'error') afterSave = false;
			})
			.then((un) => (alive ? (unlisten = un) : un()));
		load(id, false);
		return () => {
			alive = false;
			unlisten?.();
		};
	});

	async function load(id: number, refresh: boolean) {
		try {
			const s = await api.getChanges(id, refresh);
			if (id === pid) st = s;
		} catch (e) {
			app.error(e);
		}
	}

	const set = $derived(st?.set ?? null);
	const kind = $derived(st?.kind ?? 'branch');
	const busy = $derived(!st || st.state === 'waiting' || st.state === 'computing' || st.state === 'idle' || st.stale);
	const ready = $derived(st?.state === 'ready' && !st.stale && !!set);
	const roots = $derived(set ? buildableRoots(set.roots) : []);
	const chips = $derived(set ? chipCounts(set) : []);
	/** "with defer" next to the build buttons: null follows the default (ruling 23: the project's
	 * defer toggle is on and a production manifest is set); a tick overrides it */
	let deferPick = $state<boolean | null>(null);
	const withDefer = $derived(deferPick ?? set?.command.deferDefault ?? false);
	const deferOn = $derived(!!set?.command.defer && withDefer);
	const oldProd = $derived(set?.base.kind === 'production' && (set.base.manifestAge ?? 0) > PROD_WARN_SECS);
	const baseLabel = $derived.by(() => {
		if (!set) return '';
		let l = set.base.label;
		// the backend's production line leaves the age to manifestAge
		if (set.base.manifestAge != null && !l.includes('generated')) {
			const [head, ...rest] = l.split(', ');
			// the same relative time as the top bar ("2h ago")
			const at = new Date(app.now - set.base.manifestAge * 1000).toISOString();
			l = [head, `generated ${formatAge(at, app.now)}`, ...rest].join(', ');
		}
		return set.base.includesMergedNote && !l.includes('merged') ? `${l}, includes changes merged since you branched` : l;
	});
	/** My dev: when the snapshot was last updated and by which run (spec D9); the run's command
	 * while it is stored, else its number */
	const snapshot = $derived.by(() => {
		if (set?.base.kind !== 'myDev' || !set.base.snapshotAt) return null;
		const at = set.base.snapshotAt;
		return { at, ago: formatAge(at, app.now), run: set.base.snapshotRunId, command: set.base.snapshotRunCommand };
	});

	/** The empty My dev state's button: a build command to finish in the command bar. */
	async function prefillBuild() {
		app.commandText = 'build -s ';
		await tick();
		const el = app.commandEl;
		el?.focus();
		el?.setSelectionRange(el.value.length, el.value.length);
	}
	const primaryBuild = $derived(set ? defaultBuild(set) : 'changed');
	const counts = $derived({ changed: roots.length, outstanding: set ? recommendation(set).pending : 0, impacted: set?.impact.length ?? 0 });

	// ---- Compare with prod (compare spec D2, D8, §3): Production and My dev bases only ----
	let diffs = $state.raw<DiffResults | null>(null);
	// open panels per project, kept across navigation (back from the SQL workbench)
	const openCompare = $derived(openPanels(pid));
	let confirmingAll = $state(false);
	let confirmAllTimer: ReturnType<typeof setTimeout> | undefined;
	const offered = $derived(!!set && compareOffered(set.base.kind, diffs));
	const needsProd = $derived(!!set && compareNeedsProd(set.base.kind, diffs));
	const unsupported = $derived(offered ? unsupportedNote(diffs) : null);
	const toCompare = $derived(comparable(diffs));
	/** The models "Compare all" started; cleared when none of them is queued or running. */
	let batch = $state<string[]>([]);
	const batchLeft = $derived(batch.filter((uid) => diffs?.nodes.find((n) => n.uniqueId === uid)?.phase !== 'idle'));
	$effect(() => {
		if (batch.length && !batchLeft.length) batch = [];
	});

	async function loadDiffs(id: number) {
		try {
			const d = await api.diffResults(id);
			if (id === pid) diffs = d;
		} catch (e) {
			app.error(e);
		}
	}
	// on open and whenever the set is recomputed (a build, a save, another base)
	$effect(() => {
		const id = pid;
		void set?.computedAt;
		untrack(() => loadDiffs(id));
	});
	// queued and running compares finish in the backend, also while the page was closed: poll
	$effect(() => {
		if (!comparing(diffs)) return;
		const id = pid;
		const t = setInterval(() => loadDiffs(id), 1000);
		return () => clearInterval(t);
	});

	/** Marks a node queued at once, so the row answers before the next poll. */
	function markQueued(uids: string[]) {
		if (!diffs) return;
		const ids = new Set(uids);
		diffs = { ...diffs, nodes: diffs.nodes.map((n): DiffNode => (ids.has(n.uniqueId) ? { ...n, phase: 'queued', error: null, cancelled: false } : n)) };
	}

	/** One compare. Only a compare the user started by hand opens its panel when it finishes;
	 * after "Compare all" the summary lines carry the signal. */
	function compareOne(uid: string, byHand = true) {
		const id = pid;
		const open = openCompare;
		markQueued([uid]);
		api.compareModel(id, uid).then(
			(s) => {
				if (byHand && s.result.inProd) open.add(uid);
				loadDiffs(id);
			},
			(e) => {
				// the row shows the failure (or the cancel) from the backend's state
				if (String(e) !== SHOW_CANCELLED) open.delete(uid);
				loadDiffs(id);
			}
		);
	}

	/** Every model a guard lets through; above 10 it takes a second click (spec §3). */
	function compareAll() {
		const uids = toCompare.map((n) => n.uniqueId);
		if (!uids.length) return;
		if (uids.length > COMPARE_CONFIRM_ABOVE && !confirmingAll) {
			confirmingAll = true;
			clearTimeout(confirmAllTimer);
			confirmAllTimer = setTimeout(() => (confirmingAll = false), CONFIRM_MS);
			return;
		}
		confirmingAll = false;
		clearTimeout(confirmAllTimer);
		batch = uids;
		for (const uid of uids) compareOne(uid, false);
	}

	async function cancelCompare(uid: string) {
		try {
			await api.cancelDiff(pid, uid);
		} catch (e) {
			app.error(e);
		}
		loadDiffs(pid);
	}

	async function cancelAll() {
		const uids = [...batchLeft];
		batch = [];
		await Promise.all(uids.map((uid) => api.cancelDiff(pid, uid).catch((e) => app.error(e))));
		loadDiffs(pid);
	}

	async function drill(uid: string, what: DrillWhat) {
		const name = set?.roots.find((r) => r.uniqueId === uid)?.name ?? uid;
		try {
			const sql = await api.diffDrillSql(pid, uid, what);
			openCompare.add(uid);
			goto(sqlHref(pid, sql, what.kind === 'column' ? `${name}.${what.column}` : `${name}, ${what.kind} keys`));
		} catch (e) {
			app.error(e);
		}
	}

	async function ignoreColumn(uid: string, column: string, ignore: boolean) {
		const current = diffs?.nodes.find((n) => n.uniqueId === uid)?.ignored ?? [];
		const next = ignore ? [...new Set([...current, column])] : current.filter((c) => c !== column);
		try {
			await api.setDiffIgnored(pid, uid, next);
		} catch (e) {
			app.error(e);
		}
		loadDiffs(pid);
	}

	const compareView = $derived<CompareView | null>(
		offered && diffs
			? {
					nodes: new Map(diffs.nodes.map((n) => [n.uniqueId, n])),
					open: openCompare,
					prodManifestAt: diffs.prodManifestAt,
					ontoggle: (uid) => (openCompare.has(uid) ? openCompare.delete(uid) : openCompare.add(uid)),
					oncompare: (uid) => compareOne(uid),
					oncancel: cancelCompare,
					ondrill: drill,
					onignore: ignoreColumn
				}
			: null
	);

	$effect(() => {
		// the open diff closes when its file leaves the set (another base, a revert, Production)
		if (diffPath && set && !set.files.some((f) => f.path === diffPath)) diffPath = null;
	});
	$effect(() => {
		void pid;
		diffPath = null;
	});

	$effect(() => {
		// a chip whose count went to zero after a recompute clears itself
		if (chip && set && !chips.some((c) => c.chip === chip)) chip = null;
	});

	function kindTitle(k: ChangeBaseKind): string | undefined {
		if (st?.availableKinds.includes(k) ?? true) return undefined;
		return k === 'production' ? 'Pick a folder with a production manifest.json with defer in the command bar' : 'Not a git repository, so only Production and My dev can be compared';
	}

	async function setKind(k: ChangeBaseKind) {
		if (!st || !st.availableKinds.includes(k) || (k === kind && st.state !== 'error')) return;
		st = { ...st, kind: k, state: 'computing' };
		chip = null;
		try {
			await api.setChangeBase(pid, k);
		} catch (e) {
			app.error(e);
		}
	}

	function refresh() {
		afterSave = false;
		load(pid, true);
	}

	function cancelConfirm() {
		confirming = null;
		clearTimeout(confirmTimer);
	}

	const currentBuild = $derived(app.changeBuild(pid));
	const buildBusy = $derived(!!app.starting[pid] || !!currentBuild);

	async function build(which: BuildWhich) {
		if (buildBusy || !app.dbtReady || !ready || !set) return;
		const count = counts[which];
		if (!count) return;
		if (needsConfirm(which === 'impacted' ? count + roots.length : count) && confirming !== which) {
			confirming = which;
			clearTimeout(confirmTimer);
			confirmTimer = setTimeout(() => (confirming = null), CONFIRM_MS);
			return;
		}
		cancelConfirm();
		await app.buildChanges(pid, which, deferOn);
	}

	/** The command as the build runs it: with the defer flags when "with defer" is on. */
	function withFlags(cmd: string): string {
		const target = app.detail?.target;
		if (cmd && target) cmd += ' --target ' + (/^[\w.-]+$/.test(target) ? target : JSON.stringify(target));
		return deferOn && cmd && set?.command.defer ? `${cmd} ${set.command.defer}` : cmd;
	}

	async function copy(text: string) {
		if (!text) return;
		try {
			await navigator.clipboard.writeText(text);
			app.notify(`Copied ${text}`);
		} catch {
			app.notify(text);
		}
	}

	/** The changed nodes' names only (ruling 24); "Copy state:modified+" has the graph form. */
	function copySelector() {
		if (set) copy(selectorOf(set.command.changed));
	}

	function showLineage() {
		const href = set && lineageHref(pid, set.roots);
		if (href) goto(href);
	}

	function toggleDepth(d: number) {
		if (openDepths.has(d)) openDepths.delete(d);
		else openDepths.add(d);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && (confirming || confirmingAll)) {
			cancelConfirm();
			confirmingAll = false;
			clearTimeout(confirmAllTimer);
			e.preventDefault();
			return;
		}
		if (e.key === 'Escape' && diffPath && !app.paletteOpen) {
			diffPath = null;
			e.preventDefault();
			return;
		}
		if (isTypingTarget(e.target) || e.metaKey || e.ctrlKey || e.altKey || app.paletteOpen) return;
		const base = BASE_KINDS.find((b) => b.key === e.key);
		if (base) setKind(base.kind);
		else if (e.key === 'r') refresh();
		else if (e.key === 'b') build(primaryBuild);
		else if (e.key === 'B') build('impacted');
		else if (e.key === 'c') copySelector();
		else if (e.key === 'l') showLineage();
		else return;
		e.preventDefault();
	}
</script>

<svelte:window {onkeydown} />

<div class="page">
	<div class="head">
		<div class="bar">
			<div class="seg" role="group" aria-label="Compare with">
				{#each BASE_KINDS as b (b.kind)}
					{@const available = st?.availableKinds.includes(b.kind) ?? true}
					<button class:on={kind === b.kind} aria-pressed={kind === b.kind} disabled={!available} title={kindTitle(b.kind) ?? `${b.label} (${b.key})`} onclick={() => setKind(b.kind)}>{b.label}</button>
				{/each}
			</div>
			<button onclick={refresh} disabled={st?.state === 'computing' || st?.state === 'waiting'}>Refresh <kbd>r</kbd></button>
			<span class="spacer"></span>
			<ChangesHelp />
		</div>
		{#if set}
			<div class="base muted">
				{#if oldProd}<StatusGlyph status="warn" size={11} /><span class="sr">manifest older than 24 h:</span>{/if}
				<!-- prettier-ignore -->
				<span>{baseLabel}{#if snapshot}, updated <span title={new Date(snapshot.at).toLocaleString()}>{snapshot.ago}</span>{#if snapshot.run != null}{' by '}{#if snapshot.command}<a class="mono" href={runHref(pid, snapshot.run)} title="Run #{snapshot.run}">{snapshot.command}</a>{:else}<span title="This run is no longer stored">run #{snapshot.run}</span>{/if}{/if}{/if}</span>
			</div>
		{/if}
		{#if st?.state === 'waiting'}
			<div class="state"><StatusGlyph status="running" size={11} /> Waiting for the current run ({st.waitingFor ?? 'dbt'}) to finish</div>
		{:else if busy && set}
			<div class="state"><StatusGlyph status="running" size={11} /> {afterSave || st?.stale ? 'Recomputing after save' : 'Recomputing'}</div>
		{/if}
	</div>

	{#if st?.state === 'error' && st.errorKind === 'noMyDevSnapshot'}
		<!-- not a failure: My dev stays available and empty until a build (spec D9) -->
		<EmptyState title="Build something first" action={{ label: 'Type a build command', onclick: prefillBuild }}>
			Your next successful build or run in loupe (not <span class="mono">--empty</span>) records what it put in your dev schema. Then this page shows what is stale there, for example after you pulled main.
		</EmptyState>
	{:else if st?.state === 'error'}
		<div class="error">
			{#if st.errorKind === 'onDefaultBranch'}
				<p>{st.error ?? "You're on the default branch: nothing to compare. Use Uncommitted."}</p>
				<button onclick={() => setKind('uncommitted')}>Use Uncommitted <kbd>1</kbd></button>
			{:else if st.errorKind === 'notGit'}
				<p>{st.error ?? 'This project is not in a git repository.'}</p>
				{#if st.availableKinds.includes('production')}<button onclick={() => setKind('production')}>Use Production <kbd>3</kbd></button>{/if}
				<button onclick={() => setKind('myDev')}>Use My dev <kbd>4</kbd></button>
			{:else if st.errorKind === 'noProdManifest'}
				<p>{st.error ?? 'The defer folder has no manifest.json.'}</p>
				<p class="muted">Pick a folder with a production <span class="mono">manifest.json</span> with the defer toggle in the command bar below.</p>
			{:else if st.errorKind === 'dbt'}
				<p><StatusGlyph status="error" size={11} /> {st.error ?? 'dbt failed.'}</p>
				{#if st.dbtOutput}
					<details>
						<summary>dbt output</summary>
						<pre class="mono">{st.dbtOutput}</pre>
					</details>
				{/if}
			{:else}
				<p><StatusGlyph status="error" size={11} /> {st.error ?? 'Could not compute the changes.'}</p>
			{/if}
		</div>
	{:else if set && set.roots.length === 0}
		<EmptyState
			title="No changes against this base"
			hint="Edits show up here after a save. Keys 1 to 4 switch the base you compare with."
			shortcut={{ keys: 'r', label: 'compares again' }}
		/>
	{:else if set}
		<div class="chips seg" role="group" aria-label="Filter">
			{#each chips as c (c.chip)}
				<button class:on={chip === c.chip} onclick={() => (chip = chip === c.chip ? null : c.chip)}>
					{#if c.chip === 'failing'}<StatusGlyph status="error" size={10} />{/if}
					<span class="num">{chipText(c)}</span>
				</button>
			{/each}
		</div>
		<div class="actions">
			<div class="buttons">
				{#each [[primaryBuild, 'b'], ['impacted', 'B']] as const as [which, key] (which)}
					{#if which === 'outstanding' && !counts.outstanding}
						<button disabled title="Expand Build plan to rebuild all changed models">No outstanding builds</button>
					{:else if confirming === which && !buildBusy}
						<button class="primary" onclick={() => build(which)}>Build {counts[which]} {which} on {app.targetName}, click again to start</button>
					{:else}
						<button onclick={() => build(which)} disabled={buildBusy || !app.dbtReady || !ready || !counts[which]}>Build {counts[which]} {which} on {app.targetName} <kbd>{key === 'B' ? 'Shift B' : key}</kbd></button>
					{/if}
				{/each}
				{#if currentBuild}
					<a class="build-status" href={runHref(pid, currentBuild.id)}>
						<StatusGlyph status={currentBuild.status} />
						#{currentBuild.id} · {currentBuild.changeBuild} build {app.cancelling[currentBuild.id] ? 'cancelling' : currentBuild.status} on {currentBuild.target ?? 'default'}
					</a>
				{:else if buildBusy}
					<span class="muted" role="status">Starting build…</span>
				{/if}
				{#if set.command.defer}
					<label class="defer" title="Unbuilt upstream models resolve to production: {set.command.defer}">
						<input type="checkbox" checked={withDefer} onchange={(e) => (deferPick = e.currentTarget.checked)} /> {kind === 'myDev' ? 'with defer to production' : 'with defer'}
						{#if deferPick === null}<span class="muted">(follows command bar)</span>{/if}
					</label>
				{/if}
				<button onclick={copySelector} title={selectorOf(set.command.changed)}>Copy selector <kbd>c</kbd></button>
				<button onclick={() => copy(set.command.stateSelector)} title={set.command.stateSelector}>Copy state:modified+</button>
				<button onclick={showLineage} disabled={!roots.length}>Show in lineage <kbd>l</kbd></button>
				{#if offered && !unsupported}
					{#if batchLeft.length}
						<span class="cmpprogress">
							<StatusGlyph status="running" size={11} /> Comparing {batch.length - batchLeft.length + 1} of {batch.length}
							<button onclick={cancelAll}>Cancel all</button>
						</span>
					{:else if confirmingAll}
						<button class="primary" onclick={compareAll}>Compare {toCompare.length} models with prod, one query each on the warehouse. Click again to start</button>
					{:else}
						<button
							onclick={compareAll}
							disabled={!toCompare.length}
							title={toCompare.length ? 'Compares every changed table that has a current dev build, one at a time' : 'No changed table can be compared now: each row says why'}
							>Compare all built with prod ({toCompare.length})</button
						>
					{/if}
				{/if}
				{#if unsupported}
					<span class="muted" title={unsupported}>Compare with prod works on Snowflake and DuckDB only, not on this project's adapter.</span>
				{:else if needsProd}
					<span class="muted">Compare with prod needs a production manifest. Set the defer folder.</span>
				{/if}
				{#if !deferOn}
					<span class="nodefer muted">
						{set.command.defer ? 'Builds without defer' : 'No production manifest, so builds run without defer'}: upstream models must already exist in your dev schema.
					</span>
				{/if}
			</div>
			{#if roots.length}
				<BuildPlan {set} {pid} {build} {withFlags} disabled={buildBusy || !ready || !app.dbtReady} {confirming} target={app.targetName} />
			{/if}
		</div>
		<div class="split" class:open={!!diffPath}>
			<ChangeList {set} {pid} base={set.base.kind} {chip} {openDepths} bind:filesOpen dim={busy} {diffPath} compare={compareView} ontoggle={toggleDepth} onfile={(p) => (diffPath = diffPath === p ? null : p)} />
			{#if diffPath}
				<DiffPanel {pid} path={diffPath} version={set.computedAt} onclose={() => (diffPath = null)} />
			{/if}
		</div>
	{:else}
		<div class="empty"><StatusGlyph status="running" size={11} /> Computing what changed</div>
		<Skeleton rows={8} label="Computing what changed" />
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.head {
		padding: 8px 16px 4px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.spacer {
		flex: 1;
	}
	.base,
	.state {
		display: flex;
		align-items: center;
		gap: 6px;
		min-height: 18px;
		font-size: var(--fs-12);
		min-width: 0;
	}
	.state {
		color: var(--text);
	}
	.sr {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
	.chips {
		margin: 4px 16px 0;
		align-self: flex-start;
		flex-wrap: wrap;
	}
	.chips button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.actions {
		padding: 8px 16px;
		border-bottom: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.buttons {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
	}
	.build-status { display: inline-flex; align-items: center; gap: 5px; }
	.buttons kbd {
		margin-left: 4px;
	}
	.nodefer {
		font-size: var(--fs-12);
	}
	.cmpprogress {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.defer {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.split {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
	}
	.split.open {
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
	}
	.split > :global(*) {
		min-height: 0;
	}
	.error {
		padding: 16px;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 8px;
	}
	.error p {
		margin: 0;
		display: flex;
		align-items: center;
		gap: 6px;
	}
	details {
		width: 100%;
	}
	summary {
		cursor: pointer;
		color: var(--muted);
	}
	pre {
		margin: 8px 0 0;
		padding: 8px 12px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 320px;
		overflow: auto;
	}
	.empty {
		display: flex;
		align-items: center;
		gap: 6px;
	}
</style>
