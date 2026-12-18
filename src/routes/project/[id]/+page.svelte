<script lang="ts">
	import { page } from '$app/state';
	import { api, type ProjectHome } from '#lib/api.ts';
	import { runMenu } from '#lib/contextMenu.svelte.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { changesHref, nodeHref, runHref, runResultHref, runsHref } from '#lib/paths.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import { formatAge, formatDuration, formatScore, secondsBetween } from '#lib/format.ts';
	import { formatCounts } from '#lib/status.ts';
	import { failureLine } from '#lib/runs.ts';
	import ProjectFiles from '#lib/components/home/ProjectFiles.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';

	const pid = $derived(Number(page.params.id));
	let home = $state.raw<ProjectHome | null>(null);
	const recentRuns = $derived.by(() => {
		const active = app.active[pid] ?? {};
		const pending = Object.values(active).map(r => r.summary).reverse();
		return [...pending, ...(home?.recentRuns ?? []).filter(r => !active[r.id])].slice(0, 8);
	});

	$effect(() => {
		void app.version;
		const id = pid;
		home = null;
		api.projectHome(id).then((h) => id === pid && (home = h), (e) => app.error(e));
	});
	$effect(() => {
		app.crumbs = [{ label: 'Overview' }];
	});

	const d = $derived(app.detail);
	let checking = $state(false);
	async function recheck() {
		const id = app.projectId;
		checking = true;
		await Promise.all([app.refreshProject(), app.loadProjects()]);
		checking = false;
		if (id === app.projectId) app.notify(app.dbtReady ? 'dbt is ready' : 'dbt is still unavailable');
	}
	async function copySetup() {
		try {
			await navigator.clipboard.writeText('uv sync');
			app.notify('Copied uv sync');
		} catch {
			app.notify('Run uv sync beside pyproject.toml');
		}
	}
	/** only while a change set is in memory: home never starts dbt ls itself */
	const changeSum = $derived(changes.summary(pid));

	// One neutral line of counts in a fixed order; zero counts are hidden.
	const STATS: [string, string, string][] = [
		['model', 'model', 'models'],
		['seed', 'seed', 'seeds'],
		['snapshot', 'snapshot', 'snapshots'],
		['source', 'source', 'sources'],
		['test', 'test', 'tests'],
		['unit_test', 'unit test', 'unit tests'],
		['exposure', 'exposure', 'exposures'],
		['analysis', 'analysis', 'analyses'],
		['semantic_model', 'semantic model', 'semantic models'],
		['metric', 'metric', 'metrics'],
		['saved_query', 'saved query', 'saved queries'],
		['macro', 'macro', 'macros']
	];
	const stats = $derived(
		STATS.map(([key, one, many]) => {
			const count = d?.counts[key] ?? 0;
			return { key, count, label: count === 1 ? one : many };
		}).filter((s) => s.count > 0)
	);

	const platform = (a: string) =>
		({ snowflake: 'Snowflake', bigquery: 'BigQuery', databricks: 'Databricks', duckdb: 'DuckDB', postgres: 'Postgres', redshift: 'Redshift' })[a.toLowerCase()] ??
		a.charAt(0).toUpperCase() + a.slice(1);

	// Quick runs on the whole project. build and run touch every model, so they take a second
	// click within a few seconds.
	const QUICK = ['run', 'build', 'test', 'seed'] as const;
	const CONFIRM: readonly string[] = ['run', 'build'];
	let confirming = $state<string | null>(null);
	let confirmTimer: ReturnType<typeof setTimeout> | undefined;
	function quickRun(verb: string) {
		if (CONFIRM.includes(verb) && confirming !== verb) {
			confirming = verb;
			clearTimeout(confirmTimer);
			confirmTimer = setTimeout(() => (confirming = null), 4000);
			return;
		}
		confirming = null;
		clearTimeout(confirmTimer);
		app.run(verb);
	}

	// dbt-score: only when the project declares it (null otherwise).
	const ds = $derived(home?.dbtScore ?? d?.dbtScore ?? null);
	let scoring = $state(false);
	async function rescore() {
		const id = pid;
		scoring = true;
		try {
			const s = await api.runDbtScore(id);
			if (home && id === pid) home = { ...home, dbtScore: s };
		} catch (e) {
			app.error(e);
		} finally {
			scoring = false;
		}
	}

	async function openEditor() {
		try {
			await api.openProjectInEditor(pid);
		} catch (e) {
			app.error(e);
		}
	}
</script>

<div class="page">
	{#if d}
		<header>
			<div class="title">
				<h1 class="ellipsis">{d.project.name}</h1>
				<button onclick={openEditor} title="Open the project folder in Zed">Open in Zed</button>
			</div>
			<div class="line muted">
				<span class="mono ellipsis path" title={d.project.path}>{d.project.path}</span>
			</div>
			<div class="line">
				{#if d.adapter}<span class="chip">{platform(d.adapter)}</span>{/if}
				{#if d.profile}<span><span class="muted">profile</span> <span class="mono">{d.profile}</span></span>{/if}
				<span>
					<span class="muted">target</span>
					<span class="mono">{d.target ?? d.defaultTarget ?? 'default'}</span>{#if !d.target && d.defaultTarget}<span class="muted">&nbsp;(default)</span>{/if}
				</span>
				{#if d.manifestParsedAt}<span class="muted">parsed {formatAge(d.manifestParsedAt, app.now)}</span>{/if}
			</div>
			<div class="line environment" id="environment">
				<strong>Environment</strong>
				<span class="chip">uv</span>
				<span>dbt {d.project.dbt.version ?? 'unavailable'}</span>
				<code class="ellipsis" title={d.project.dbt.path}>{d.project.dbt.path}</code>
			</div>
			{#if d.project.dbt.problem}
				<div class="setup" role="status">
					<p>{d.project.dbt.problem}</p>
					{#if !d.project.dbt.found}
						<button onclick={copySetup}>Copy uv sync</button>
					{/if}
					<button onclick={recheck} disabled={checking}>{checking ? 'Checking…' : 'Recheck'}</button>
				</div>
			{/if}
			{#if changeSum}
				<div class="line">
					<span class="num">{changeSum.label}: {changeSum.changed} changed, {changeSum.downstream} downstream</span>
					<a href={changesHref(pid)}>Open</a>
				</div>
			{/if}
			<div class="line stats">
				{#each stats as s (s.key)}
					<span><span class="num">{s.count.toLocaleString()}</span> <span class="muted">{s.label}</span></span>
				{/each}
			</div>
			{#if ds}
				{@const busy = scoring || ds.running}
				<div class="line score">
					<span class="muted">dbt-score</span>
					{#if ds.score != null}
						<span class="verdict">
							<span class="num">{formatScore(ds.score)}</span>
							<StatusGlyph status={ds.pass === false ? 'fail' : 'pass'} />
							<span><span class:err={ds.pass === false}>{ds.pass === false ? 'fail' : 'pass'}</span>{#if ds.failProjectUnder != null}<span class="muted num">, min {ds.failProjectUnder}</span>{/if}</span>
						</span>
					{:else if busy}
						<span class="verdict"><StatusGlyph status="running" /><span class="muted">scoring</span></span>
					{/if}
					{#if ds.computedAt}<span class="muted">{formatAge(ds.computedAt, app.now)}</span>{/if}
					<button class="ghost rescore" onclick={rescore} disabled={busy} title="Run dbt-score again">{busy ? 'scoring' : 're-run'}</button>
				</div>
				{#if ds.error}
					<div class="line"><span class="scoreerr mono ellipsis" title={ds.error}><StatusGlyph status="error" /> {ds.error.split('\n').filter(Boolean).at(-1)}</span></div>
				{/if}
			{/if}
			<div class="line quick">
				<span class="muted">Whole project</span>
				{#each QUICK as verb (verb)}
					{#if confirming === verb}
						<button class="primary" onclick={() => quickRun(verb)} title="Runs dbt {verb} on every node">Confirm {verb} all</button>
					{:else}
						<button onclick={() => quickRun(verb)} disabled={!app.dbtReady}>{verb}</button>
					{/if}
				{/each}
				{#if confirming}<span class="muted">{d.counts.model ?? 0} models, click again to start</span>{/if}
			</div>
		</header>
	{/if}
	<div class="cols">
		<section>
			<h2>Needs attention</h2>
			{#if home}
				<div class="list">
					{#each home.attention as a (a.uniqueId)}
						<a class="row" href={a.runId != null ? runResultHref(pid, a.runId, a.uniqueId) : nodeHref(pid, a.uniqueId)}>
							<StatusGlyph status={app.liveStatus(a.uniqueId) ?? a.status} />
							<span class="name full">{a.name}</span>
							<span class="muted st">{a.status}</span>
							<span class="msg mono muted ellipsis" title={a.message ?? undefined}>{failureLine(a)}</span>
							<span class="muted num age">{formatAge(a.completedAt, app.now)}</span>
						</a>
					{:else}
						<div class="empty">Nothing failing or warning in the latest results</div>
					{/each}
				</div>
				{#if ds && ds.findings.length}
					<h2 class="second">
						dbt-score
						<span class="muted sub">{ds.failingItems ? `${ds.failingItems} below ${ds.failAnyItemUnder ?? 'threshold'}, ` : ''}{ds.itemsWithFindings} of {ds.items.toLocaleString()} with findings</span>
					</h2>
					<div class="list">
						{#each ds.findings as f (f.uniqueId)}
							<a class="row" href={nodeHref(pid, f.uniqueId)}>
								<StatusGlyph status={f.failing ? 'fail' : 'warn'} />
								<TypeGlyph type={f.resourceType} />
								<span class="name ellipsis">{f.name}</span>
								<span class="msg mono muted ellipsis" title={f.rules.join(', ')}>{f.rules.join(', ')}</span>
								<span class="num age" class:err={f.failing}>{formatScore(f.score)}</span>
							</a>
						{/each}
					</div>
				{/if}
				<h2 class="second">Recently edited</h2>
				<div class="list">
					{#each home.recentEdits as e (e.path)}
						{@const inner = `${e.path}`}
						<svelte:element this={e.uniqueId ? 'a' : 'div'} class="row" href={e.uniqueId ? nodeHref(pid, e.uniqueId, 'code') : undefined}>
							<TypeGlyph type="model" />
							<span class="name mono ellipsis">{inner}</span>
							<span class="muted age">saved {formatAge(e.savedAt, app.now)}, </span>
							{#if e.parseState === 'error'}
								<StatusGlyph status="error" /><span class="err">parse failed</span>
							{:else if e.parseState === 'pending'}
								<StatusGlyph status="running" /><span class="muted">parsing</span>
							{:else}
								<span class="muted">parsed</span>
							{/if}
						</svelte:element>
					{:else}
						<div class="empty">Saved files show up here as loupe sees them change</div>
					{/each}
				</div>
			{/if}
		</section>
		<section>
			<div class="h">
				<h2>Recent runs</h2>
				<a href={runsHref(pid) + '?sources=open'}>Run sources</a>
				<a href={runsHref(pid)}>All runs</a>
			</div>
			{#if home}
				<div class="list">
					{#each recentRuns as r (r.id)}
						<a class="row" use:runMenu={r} href={runHref(pid, r.id)}>
							<StatusGlyph status={r.status} />
							<span class="mono name ellipsis">{r.command}</span>
							{#if r.source !== 'local'}<span class="chip prod">{r.source}</span>{/if}
							<span class="muted num counts ellipsis">{formatCounts(r.counts)}</span>
							<span class="muted num age">{formatDuration(secondsBetween(r.startedAt, r.finishedAt))}</span>
						</a>
					{:else}
						<div class="empty">No runs yet. <a href={runsHref(pid) + '?sources=open'}>Import run history</a> from a mounted folder.</div>
					{/each}
				</div>
			{/if}
		</section>
	</div>
	<ProjectFiles {pid} />
</div>

<style>
	.environment code {
		min-width: 0;
		color: var(--muted);
	}
	.environment:target, .setup {
		background: var(--raised);
		border-left: 3px solid var(--warn);
		padding: 8px;
		overflow-wrap: anywhere;
	}
	.setup p { margin: 0 0 6px; }
	.page {
		flex: 1;
		overflow-y: auto;
		padding: 16px 24px 24px;
	}
	header {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin-bottom: 24px;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	h1 {
		flex: 1;
		font-size: 22px;
		font-weight: 600;
	}
	.title button {
		flex: none;
	}
	.line {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px 16px;
		min-height: 22px;
		min-width: 0;
	}
	.path {
		max-width: 100%;
	}
	.stats {
		gap: 4px 14px;
	}
	.score {
		gap: 4px 10px;
	}
	.verdict {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.scoreerr {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--fs-12);
		color: var(--err);
	}
	.rescore {
		height: 20px;
		padding: 0 6px;
		font-size: var(--fs-12);
	}
	.sub {
		font-size: var(--fs-12);
		font-weight: 400;
		margin-left: 6px;
	}
	.quick {
		gap: 8px;
		margin-top: 4px;
	}
	.quick button {
		font-family: var(--font-mono);
		font-size: var(--fs-12);
		font-weight: 500;
		min-width: 56px;
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
		gap: 32px;
	}
	.h {
		display: flex;
		align-items: baseline;
		gap: 14px;
	}
	h2 {
		margin-right: auto;
		margin-bottom: 8px;
	}
	.second {
		margin-top: 24px;
	}
	.list {
		background: var(--surface);
		border: 1px solid var(--border-subtle);
		border-radius: var(--radius);
		overflow: hidden;
	}
	.row:last-child {
		border-bottom: 0;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--row);
		padding: 0 8px;
		border-bottom: 1px solid var(--border-subtle);
		color: var(--text);
	}
	a.row:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.name {
		flex: 0 1 auto;
		min-width: 80px;
	}
	.st {
		flex: none;
	}
	/* Needs attention: the whole name, the message gives way */
	.name.full {
		font-weight: 500;
		flex: none;
		white-space: nowrap;
	}
	.msg {
		min-width: 0;
	}
	.msg,
	.counts {
		flex: 1;
	}
	.age {
		flex: none;
		margin-left: auto;
		font-size: var(--fs-12);
	}
	.err {
		color: var(--err);
	}
	@media (max-width: 960px) {
		.cols {
			grid-template-columns: minmax(0, 1fr);
			gap: 24px;
		}
	}
</style>
