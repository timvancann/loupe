<script lang="ts">
	// A `meta` object as a key/value list, never raw JSON: scalars as text (web and mail links
	// clickable, opened in the system browser), lists of scalars as chips, nested objects as an
	// indented sub-list whose keys show their dotted path. Long values wrap; long keys wrap only
	// after a `.` or `_`.
	import { api } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { isWebUrl } from '#lib/links.ts';

	let { meta }: { meta: Record<string, unknown> } = $props();

	type Obj = Record<string, unknown>;
	const isObj = (v: unknown): v is Obj => v !== null && typeof v === 'object' && !Array.isArray(v);
	const isScalar = (v: unknown) => v === null || (typeof v !== 'object' && typeof v !== 'function');
	const text = (v: unknown) => (v === null ? 'null' : String(v));
	/** a key cut after each `.` and `_`: the only places a long key may wrap */
	const parts = (k: string) => k.split(/(?<=[._])/);

	async function open(e: MouseEvent, url: string) {
		e.preventDefault();
		try {
			await api.openUrl(url);
		} catch (err) {
			app.error(err);
		}
	}
</script>

{#snippet scalar(v: unknown)}
	{#if typeof v === 'string' && isWebUrl(v)}
		<a href={v.trim()} onclick={(e) => open(e, v.trim())} title="Open in your browser">{v}</a>
	{:else}
		<span class:muted={v === null || v === ''} class:num={typeof v === 'number'}>{v === '' ? 'empty' : text(v)}</span>
	{/if}
{/snippet}

{#snippet key(k: string)}{#each parts(k) as p, i (i)}{#if i}<wbr />{/if}{p}{/each}{/snippet}

{#snippet rows(obj: Obj, prefix: string, depth: number)}
	{#each Object.entries(obj) as [k, v] (k)}
		{@const path = prefix ? `${prefix}.${k}` : k}
		<div class="k mono" style:padding-left="calc({depth * 12}px + 1.5em)" title={path}>
			{#if prefix}<span class="muted">{@render key(`${prefix}.`)}</span><wbr />{/if}{@render key(k)}
		</div>
		<div class="v">
			{#if isObj(v)}
				{#if !Object.keys(v).length}<span class="muted">empty</span>{/if}
			{:else if Array.isArray(v) && v.every(isScalar)}
				{#if v.length}
					<span class="chips">{#each v as x, i (i)}<span class="chip mono">{@render scalar(x)}</span>{/each}</span>
				{:else}
					<span class="muted">empty list</span>
				{/if}
			{:else if Array.isArray(v)}
				<span class="muted">{v.length} items</span>
			{:else}
				{@render scalar(v)}
			{/if}
		</div>
		{#if isObj(v)}
			{@render rows(v, path, depth + 1)}
		{:else if Array.isArray(v) && !v.every(isScalar)}
			{@render rows(Object.fromEntries(v.map((x, i) => [`[${i}]`, x])), path, depth + 1)}
		{/if}
	{/each}
{/snippet}

<div class="meta">{@render rows(meta, '', 0)}</div>

<style>
	.meta {
		display: grid;
		grid-template-columns: minmax(8em, max-content) minmax(0, 1fr);
		column-gap: 16px;
		row-gap: 2px;
		align-items: baseline;
	}
	.k,
	.v {
		min-width: 0;
		line-height: 22px;
	}
	.v {
		overflow-wrap: anywhere;
	}
	/* keys wrap only after a . or _ (the <wbr>s), never mid-word; a wrapped key indents its
	   continuation so it does not read as a new key */
	.k {
		max-width: 22em;
		overflow-wrap: normal;
		word-break: keep-all;
		text-indent: -1.5em;
		/* one segment longer than the column: cut with an ellipsis, the full key is the tooltip */
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.chips {
		display: inline-flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.chip {
		font-size: var(--fs-12);
	}
</style>
