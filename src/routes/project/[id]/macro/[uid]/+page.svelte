<script lang="ts">
	// A macro: its source, arguments, the nodes that call it, and the macros it calls and is
	// called by. Project and package macros open in the editor; dbt's built-ins have no file.
	import { page } from '$app/state';
	import { api, type MacroDetail, type MacroOrigin, type MacroRef } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { macroCrumbs } from '#lib/stores/crumbs.ts';
	import { macroHref, nodeHref } from '#lib/paths.ts';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import CodeView from '#lib/components/common/CodeView.svelte';
	import EmptyState from '#lib/components/common/EmptyState.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	const pid = $derived(Number(page.params.id));
	const uid = $derived(page.params.uid ?? '');
	let m = $state.raw<MacroDetail | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		void app.version;
		const [p, u] = [pid, uid];
		api.getMacro(p, u).then(
			(d) => {
				if (p === pid && u === uid) {
					m = d;
					error = null;
				}
			},
			(e) => {
				if (p === pid && u === uid) {
					m = null;
					error = String(e);
				}
			}
		);
	});

	const ORIGIN: Record<MacroOrigin, string> = { project: 'project', package: 'package', dbt: 'dbt built-in' };

	$effect(() => {
		if (!m || m.uniqueId !== uid) return;
		const it = app.tree.find((t) => t.uniqueId === m!.uniqueId);
		app.crumbs = it ? macroCrumbs(pid, it) : [{ label: 'macros' }, { label: m.packageName }, { label: m.name, href: macroHref(pid, m.uniqueId) }];
	});

	async function openEditor() {
		try {
			await api.openInEditor(pid, uid);
		} catch (e) {
			app.error(e);
		}
	}
</script>

{#snippet macroList(title: string, list: MacroRef[])}
	<h2>{title}{#if list.length}&nbsp;<span class="muted num">({list.length})</span>{/if}</h2>
	<ul>
		{#each list as r (r.uniqueId)}
			<li>
				<TypeGlyph type="macro" />
				<a class="ellipsis" href={macroHref(pid, r.uniqueId)}>{r.name}</a>
				{#if r.packageName !== m?.packageName}<span class="muted ellipsis">{r.packageName}</span>{/if}
			</li>
		{:else}
			<li class="muted">{title === 'Called by' ? 'Not called by other macros' : 'Calls no other macros'}</li>
		{/each}
	</ul>
{/snippet}

{#if error && !m}
	<EmptyState title="Macro not found" hint={error} />
{:else if !m}
	<Skeleton rows={10} label="Loading macro" />
{:else}
	<div class="macro">
		<header>
			<div class="top">
				<h1 class="ellipsis"><TypeGlyph type="macro" size={14} /> <span class="ellipsis">{m.name}</span></h1>
				{#if m.canOpen}<button onclick={openEditor}>Open in Zed</button>{/if}
			</div>
			<div class="line">
				<span class="chip">{ORIGIN[m.origin]}</span>
				<span>{m.packageName}</span>
				{#if m.path}<span class="mono path ellipsis muted">{m.path}</span>{/if}
			</div>
		</header>
		<div class="body">
			<div class="code">
				{#if m.sql}
					{#key m.uniqueId}<CodeView code={m.sql} />{/key}
				{:else}
					<EmptyState title="No source" hint="dbt has no source for this macro." />
				{/if}
			</div>
			<aside>
				{#if m.description}
					<h2>Description</h2>
					<p>{m.description}</p>
				{/if}
				{#if m.arguments.length}
					<h2>Arguments</h2>
					<ul class="args">
						{#each m.arguments as a (a.name)}
							<li>
								<span class="mono">{a.name}</span>{#if a.dataType}<span class="muted mono atype">{a.dataType}</span>{/if}
								{#if a.description}<div class="muted">{a.description}</div>{/if}
							</li>
						{/each}
					</ul>
				{/if}
				<h2>Used by <span class="muted num">({m.usedBy.length})</span></h2>
				<ul>
					{#each m.usedBy as r (r.uniqueId)}
						<li>
							<TypeGlyph type={r.resourceType} live={app.liveStatus(r.uniqueId)} />
							<a class="ellipsis" href={nodeHref(pid, r.uniqueId)} use:nodeMenu={r}>{r.name}</a>
							{#if r.status && !app.liveStatus(r.uniqueId)}<StatusGlyph status={r.status} />{/if}
						</li>
					{:else}
						<li class="muted">No model, test or other node calls it directly</li>
					{/each}
				</ul>
				{@render macroList('Calls', m.calls)}
				{@render macroList('Called by', m.calledBy)}
			</aside>
		</div>
	</div>
{/if}

<style>
	.macro {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	header {
		padding: 12px 16px 8px;
		display: flex;
		flex-direction: column;
		gap: 4px;
		border-bottom: 1px solid var(--border);
	}
	.top {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	h1 {
		flex: 1;
		font-size: var(--fs-18);
		font-weight: 600;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 22px;
		min-width: 0;
	}
	.path {
		margin-left: auto;
	}
	.body {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(220px, 320px);
	}
	.code {
		min-height: 0;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.code > :global(*) {
		flex: 1;
	}
	aside {
		border-left: 1px solid var(--border);
		padding: 12px 16px;
		overflow-y: auto;
		min-height: 0;
	}
	h2 {
		margin: 0 0 6px;
	}
	ul + h2,
	p + h2 {
		margin-top: 20px;
	}
	p {
		margin: 0;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--row);
		min-width: 0;
	}
	.atype {
		margin-left: 6px;
	}
	.args li {
		display: block;
		height: auto;
		padding: 2px 0;
	}
	@media (max-width: 900px) {
		.body {
			grid-template-columns: 1fr;
			grid-template-rows: minmax(240px, 1fr) auto;
		}
		aside {
			border-left: none;
			border-top: 1px solid var(--border);
		}
	}
</style>
