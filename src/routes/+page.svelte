<script lang="ts">
	// Project list: name, path, dbt version and flavour, running state, latest run, and the
	// environment problem with its fix. Unlink forgets a project after a confirm: its runs,
	// history and cache go, the folder on disk stays.
	import { listShortcut } from '#lib/keys.ts';
	import { goto } from '$app/navigation';
	import { api, type Project } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { pickFolder } from '#lib/dialog.ts';
	import { homeHref } from '#lib/paths.ts';
	import { formatAge } from '#lib/format.ts';
	import { forgetRecent } from '#lib/recent.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let active = $state(0);
	let adding = $state(false);
	/** the project whose Unlink waits for a confirm */
	let confirming = $state<number | null>(null);
	let unlinking = $state(false);

	$effect(() => {
		app.crumbs = [];
	});

	async function addFolder() {
		const path = await pickFolder('/Users/demo/projects');
		if (!path) return;
		adding = true;
		try {
			const added = await api.addFolder(path);
			app.notify(added.length ? `Added ${added.map((p) => p.name).join(', ')}` : `No new dbt projects found in ${path}`);
			await app.loadProjects();
		} catch (e) {
			app.error(e);
		} finally {
			adding = false;
		}
	}

	async function unlink(p: Project) {
		unlinking = true;
		try {
			await api.removeProject(p.id);
			forgetRecent(p.id);
			app.notify(`Unlinked ${p.name}`);
			await app.loadProjects();
			active = Math.min(active, Math.max(0, app.projects.length - 1));
		} catch (e) {
			app.error(e);
		} finally {
			unlinking = false;
			confirming = null;
		}
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && confirming !== null && !unlinking) {
			confirming = null;
			e.preventDefault();
			return;
		}
		const n = app.projects.length;
		if (!n || confirming !== null || !listShortcut(e) || app.switcherOpen || app.shortcutsOpen || app.paletteOpen) return;
		if (e.key === 'ArrowDown') active = (active + 1) % n;
		else if (e.key === 'ArrowUp') active = (active - 1 + n) % n;
		else if (e.key === 'Enter') goto(homeHref(app.projects[active].id));
		else return;
		e.preventDefault();
	}
</script>

<svelte:window {onkeydown} />

<div class="page">
	<div class="head">
		<h2>Projects</h2>
		<button class="primary" onclick={addFolder} disabled={adding}>{adding ? 'Scanning' : 'Add folder'}</button>
	</div>
	<div class="list" role="listbox" aria-label="Projects">
		{#each app.projects as p, i (p.id)}
			<div class="row" class:on={i === active} role="option" aria-selected={i === active} tabindex="-1" onmouseenter={() => (active = i)}>
				<a class="main" href={homeHref(p.id)}>
					<div class="line">
						<span class="name">{p.name}</span>
						<span class="muted mono ellipsis path">{p.path}</span>
						<span class="muted ver">{p.dbt.version ? `dbt ${p.dbt.version} ${p.dbt.flavour === 'oss' ? 'oss' : p.dbt.flavour === 'full' ? 'full' : ''}` : ''}</span>
						<span class="run">
							{#if p.running}
								<StatusGlyph status="running" /><span>running</span>
							{:else if p.latestRun}
								<StatusGlyph status={p.latestRun.status} />
								<span class="muted num">{formatAge(p.latestRun.finishedAt ?? p.latestRun.startedAt, app.now)}</span>
							{:else}
								<span class="muted">no runs</span>
							{/if}
						</span>
					</div>
					{#if p.dbt.problem}
						<div class="problem"><StatusGlyph status="warn" /><span>{#each p.dbt.problem.split('`') as part, j (j)}{#if j % 2}<code class="mono">{part}</code>{:else}{part}{/if}{/each}</span></div>
					{/if}
				</a>
				<div class="actions">
					{#if confirming === p.id}
						<span class="muted">{p.running ? 'Cancel its run and forget' : 'Forget'} its runs and history? The folder stays.</span>
						<button class="danger" onclick={() => unlink(p)} disabled={unlinking}>{unlinking ? 'Unlinking' : 'Unlink'}</button>
						<button class="ghost" onclick={() => (confirming = null)} disabled={unlinking}>Cancel</button>
					{:else}
						<button class="ghost unlink" onclick={() => (confirming = p.id)} title="Remove {p.name} from loupe; the folder on disk stays">Unlink</button>
					{/if}
				</div>
			</div>
		{:else}
			<div class="empty">
				Choose a trusted folder containing <code>dbt_project.yml</code> or its parent.
				Loupe discovers projects inside it and uses each project’s dbt executable from its uv environment.
			</div>
		{/each}
	</div>
</div>

<style>
	.page {
		flex: 1;
		overflow-y: auto;
		padding: 24px 32px;
		max-width: 1100px;
		width: 100%;
		margin: 0 auto;
	}
	h2 {
		font-size: var(--fs-18);
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 12px;
	}
	.list {
		border-top: 1px solid var(--border);
	}
	.row {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		padding: 0 12px;
		border-bottom: 1px solid var(--border-subtle);
	}
	.row.on {
		background: var(--selected);
		box-shadow: inset 3px 0 var(--accent);
	}
	.main {
		flex: 1;
		min-width: 0;
		color: var(--text);
	}
	.main:hover {
		text-decoration: none;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 16px;
		height: 40px;
	}
	.name {
		font-weight: 600;
		flex: none;
		min-width: 120px;
	}
	.path {
		flex: 1;
	}
	.ver {
		flex: none;
	}
	.run {
		flex: none;
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 90px;
	}
	.actions {
		flex: none;
		display: flex;
		align-items: center;
		gap: 8px;
		height: 40px;
	}
	.unlink {
		visibility: hidden;
	}
	.row.on .unlink,
	.unlink:focus-visible {
		visibility: visible;
	}
	button.danger {
		color: var(--err);
		border-color: var(--err);
	}
	.problem {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--warn);
		padding-bottom: 10px;
		margin-top: -4px;
	}
</style>
