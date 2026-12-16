<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type NodeDetail } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { scopedCommand, type Action, type Scope, type Verb } from '#lib/keys.ts';
	import { nodeHref, tabsFor, TABS, testHref, type Tab } from '#lib/paths.ts';
	import { nodeCrumbs } from '#lib/stores/crumbs.ts';
	import ModelHeader from '#lib/components/model/ModelHeader.svelte';
	import OverviewTab from '#lib/components/model/OverviewTab.svelte';
	import ExposureOverview from '#lib/components/model/ExposureOverview.svelte';
	import CodeTab from '#lib/components/model/CodeTab.svelte';
	import ColumnsTab from '#lib/components/model/ColumnsTab.svelte';
	import DataTab from '#lib/components/model/DataTab.svelte';
	import LineageView from '#lib/components/lineage/LineageView.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	const pid = $derived(Number(page.params.id));
	const uid = $derived(page.params.uid ?? '');
	const column = $derived(page.url.searchParams.get('column'));
	/** Show in lineage from Changes: the other changed roots (ruling 21) */
	const otherRoots = $derived(page.url.searchParams.getAll('roots'));
	const rootName = (id: string) => app.tree.find((t) => t.uniqueId === id)?.name ?? id.split('.').pop() ?? id;
	/** a root's lineage, carrying the other roots along (this node included) */
	function rootHref(id: string): string {
		const q = new URLSearchParams();
		for (const r of [uid, ...otherRoots]) if (r !== id) q.append('roots', r);
		return `${nodeHref(pid, id, 'lineage')}&${q}`;
	}

	let node = $state.raw<NodeDetail | null>(null);
	const tabs = $derived<Tab[]>(node ? tabsFor(node) : [...TABS]);
	const tab = $derived((tabs as string[]).includes(page.url.searchParams.get('tab') ?? '') ? (page.url.searchParams.get('tab') as Tab) : 'overview');
	let error = $state<string | null>(null);
	let codeView = $state<'source' | 'compiled'>('source');

	$effect(() => {
		void app.version;
		const [p, u] = [pid, uid];
		api.getNode(p, u).then(
			(n) => {
				if (p !== pid || u !== uid) return;
				// a test's result lives in its node's Tests section: show it there
				if (n.testOf) {
					goto(testHref(p, n.testOf, n.uniqueId), { replace: true });
					return;
				}
				node = n;
				error = null;
			},
			(e) => (error = String(e))
		);
	});

	$effect(() => {
		const n = node;
		if (!n || n.uniqueId !== uid) return;
		const folder = app.tree.find((t) => t.uniqueId === n.uniqueId)?.folder ?? '';
		app.crumbs = nodeCrumbs(pid, { ...n, folder });
	});

	const LABELS: Record<Tab, string> = { overview: 'Overview', lineage: 'Lineage', code: 'Code', columns: 'Columns', data: 'Data' };

	function setTab(t: Tab, col?: string | null) {
		goto(nodeHref(pid, uid, t, col ?? undefined), { replace: true, reset: false });
	}

	function runScoped(verb: Verb, scope: Scope) {
		if (!node) return;
		const sel = node.resourceType === 'source' ? `source:${node.name}` : node.name;
		app.run(scopedCommand(verb, sel, scope));
	}

	async function openEditor() {
		try {
			await api.openInEditor(pid, uid);
		} catch (e) {
			app.error(e);
		}
	}

	async function copyRelation() {
		if (!node?.relation) return;
		try {
			await navigator.clipboard.writeText(node.relation);
			app.notify(`Copied ${node.relation}`);
		} catch {
			app.notify(node.relation);
		}
	}

	function handle(a: Action) {
		switch (a.type) {
			case 'tab':
				if (tabs[a.index]) setTab(tabs[a.index]);
				break;
			case 'pickScope':
				app.pendingVerb = a.verb;
				break;
			case 'runScoped':
				app.pendingVerb = null;
				runScoped(a.verb, a.scope);
				break;
			case 'cancelScope':
				app.pendingVerb = null;
				break;
			case 'openEditor':
				openEditor();
				break;
			case 'copyRelation':
				copyRelation();
				break;
			case 'codeView':
				codeView = a.view;
				break;
		}
	}

	$effect(() => {
		app.page = { model: true, codeTab: tab === 'code', handle };
		return () => {
			app.page = null;
			app.pendingVerb = null;
		};
	});
</script>

{#if error && !node}
	<div class="empty">{error}</div>
{:else if node}
	<div class="model">
		<ModelHeader {node} onrun={runScoped} onopen={openEditor} oncopy={copyRelation} />
		<div class="tabs" role="tablist">
			{#each tabs as t, i (t)}
				<button role="tab" aria-selected={tab === t} class:on={tab === t} onclick={() => setTab(t)} title="{LABELS[t]} ({i + 1})">{LABELS[t]}</button>
			{/each}
		</div>
		<div class="content">
			{#key node.uniqueId}
				{#if tab === 'overview' && node.exposure}
					<ExposureOverview {node} exposure={node.exposure} {pid} />
				{:else if tab === 'overview'}
					<OverviewTab {node} {pid} />
				{:else if tab === 'lineage'}
					{#if otherRoots.length}
						<div class="notice roots">
							<span class="reason">Also changed:
								{#each otherRoots as r, i (r)}<a href={rootHref(r)}>{rootName(r)}</a>{i < otherRoots.length - 1 ? ', ' : ''}{/each}
							</span>
						</div>
					{/if}
					<LineageView {pid} focusId={node.uniqueId} {column} onopen={(id) => goto(nodeHref(pid, id, 'lineage'))} oncolumn={(c) => setTab('lineage', c)} />
				{:else if tab === 'code'}
					<CodeTab {node} bind:view={codeView} />
				{:else if tab === 'columns'}
					<ColumnsTab {node} {pid} />
				{:else}
					<DataTab {node} {pid} />
				{/if}
			{/key}
		</div>
	</div>
{:else}
	<Skeleton rows={8} label="Loading" />
{/if}

<style>
	.model {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.roots {
		padding: 4px 16px;
		border-bottom: 1px solid var(--border);
	}
	.content {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
</style>
