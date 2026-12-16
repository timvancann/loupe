<script lang="ts">
	// Exposures have no code, columns or data: show what the YAML declares instead.
	import { api, type ExposureInfo, type NodeDetail } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import { isEmail, isWebUrl } from '#lib/links.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import MetaList from '#lib/components/common/MetaList.svelte';
	import ScoreSection from './ScoreSection.svelte';

	let { node, exposure, pid }: { node: NodeDetail; exposure: ExposureInfo; pid: number } = $props();

	// YAML block text keeps its hard wraps: reflow lines, keep blank-line paragraphs.
	const paragraphs = $derived(
		node.description
			.split(/\n\s*\n/)
			.map((p) => p.replace(/\s*\n\s*/g, ' ').trim())
			.filter(Boolean)
	);

	async function open(url: string) {
		try {
			await api.openUrl(url);
		} catch (e) {
			app.error(e);
		}
	}
</script>

<div class="cols">
	<div>
		{#if exposure.label}<p class="label">{exposure.label}</p>{/if}
		<h2>Description</h2>
		{#each paragraphs as para, i (i)}
			<p class="desc">{para}</p>
		{:else}
			<p class="desc muted">No description.</p>
		{/each}
		<h2>Depends on <span class="muted num">({node.parents.length})</span></h2>
		<ul>
			{#each node.parents as r (r.uniqueId)}
				<li>
					<TypeGlyph type={r.resourceType} live={app.liveStatus(r.uniqueId)} />
					<a href={nodeHref(pid, r.uniqueId)} use:nodeMenu={r}>{r.name}</a>
					{#if r.status && !app.liveStatus(r.uniqueId)}<StatusGlyph status={r.status} />{/if}
				</li>
			{:else}
				<li class="muted">Nothing</li>
			{/each}
		</ul>
	</div>
	<div>
		{#if node.dbtScore}<ScoreSection score={node.dbtScore} />{/if}
		<h2>Details</h2>
		<dl>
			<dt class="muted">type</dt>
			<dd>{exposure.exposureType ?? 'not set'}</dd>
			<dt class="muted">maturity</dt>
			<dd class:muted={!exposure.maturity}>{exposure.maturity ?? 'not set'}</dd>
			<dt class="muted">owner</dt>
			<dd class:muted={!exposure.ownerName && !exposure.ownerEmail}>
				{#if exposure.ownerName || exposure.ownerEmail}
					{exposure.ownerName ?? ''}
					{#if isEmail(exposure.ownerEmail)}
						{@const mail = `mailto:${exposure.ownerEmail.trim()}`}
						<a href={mail} onclick={(e) => (e.preventDefault(), open(mail))}>{exposure.ownerEmail}</a>
					{:else if exposure.ownerEmail}
						<span>{exposure.ownerEmail}</span>
					{/if}
				{:else}
					not set
				{/if}
			</dd>
			<dt class="muted">url</dt>
			<dd class:muted={!exposure.url}>
				{#if isWebUrl(exposure.url)}
					{@const url = exposure.url.trim()}
					<a class="mono" href={url} title="Open in your browser" onclick={(e) => (e.preventDefault(), open(url))}>{exposure.url}</a>
				{:else if exposure.url}
					<span class="mono">{exposure.url}</span>
				{:else}
					not set
				{/if}
			</dd>
			<dt class="muted">tags</dt>
			<dd class:muted={!node.tags.length}>{node.tags.length ? node.tags.join(', ') : 'none'}</dd>
			<dt class="muted">defined in</dt>
			<dd class="mono">{node.path ?? ''}</dd>
		</dl>
		{#if Object.keys(node.meta).length}
			<h2 class="gap">Meta</h2>
			<MetaList meta={node.meta} />
		{/if}
	</div>
</div>

<style>
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: 32px;
		padding: 16px;
		overflow-y: auto;
		flex: 1;
		min-height: 0;
		align-content: start;
	}
	h2 {
		margin-bottom: 6px;
	}
	.gap {
		margin-top: 20px;
	}
	.label {
		font-size: var(--fs-15);
		font-weight: 600;
		margin: 0 0 16px;
	}
	.desc {
		margin: 0 0 12px;
		max-width: 60ch;
	}
	.desc:last-of-type {
		margin-bottom: 20px;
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
	dl {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		column-gap: 16px;
		row-gap: 2px;
		margin: 0;
	}
	dt,
	dd {
		margin: 0;
		line-height: 22px;
		min-width: 0;
	}
	dd {
		overflow-wrap: anywhere;
	}
	@media (max-width: 960px) {
		.cols {
			grid-template-columns: 1fr;
			gap: 20px;
		}
	}
</style>
