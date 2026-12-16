<script lang="ts">
	// Artifact locations (locations spec §1, §5): folders dbt wrote with --metadata-dir. Add with
	// a folder picker and a name, remove, and see the last scan and its first error.
	import { api, type ArtifactLocation } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { onDismiss } from '#lib/dismiss.ts';
	import { formatAge } from '#lib/format.ts';
	import { pickFolder } from '#lib/dialog.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	// onadded: add_location does not scan, so the page syncs at once and the runs show up
	let {
		pid,
		locations = $bindable(),
		onadded
	}: { pid: number; locations: ArtifactLocation[]; onadded?: () => void } = $props();

	let open = $state(false);
	$effect(() => onDismiss(() => (open = false)));
	let name = $state('');
	$effect(() => {
		// the spec's default name, while it is free
		if (open && !name && !path && !locations.some((l) => l.name === 'prod')) name = 'prod';
	});
	let path = $state<string | null>(null);
	let error = $state<string | null>(null);

	const validName = $derived(/^[a-z0-9-]{1,24}$/.test(name));

	async function pick() {
		const p = await pickFolder('/Volumes/dbt-artifacts/ci');
		if (p) path = p;
	}

	async function add() {
		if (!path || !validName) return;
		try {
			locations = await api.addLocation(pid, name, path);
			path = null;
			name = '';
			error = null;
		} catch (e) {
			error = typeof e === 'string' ? e : String(e);
			return;
		}
		onadded?.();
	}

	async function remove(n: string) {
		try {
			locations = await api.removeLocation(pid, n);
		} catch (e) {
			app.error(e);
		}
	}

	function onkeydown(e: KeyboardEvent) {
		if (open && e.key === 'Escape') {
			open = false;
			e.preventDefault();
			e.stopPropagation();
		}
	}
</script>

<svelte:window {onkeydown} />

<div class="wrap">
	<button aria-expanded={open} onclick={() => (open = !open)}>Locations{#if locations.length}<span class="muted num">&nbsp;{locations.length}</span>{/if}</button>
	{#if open}
		<div class="backdrop" role="presentation" onclick={() => (open = false)}></div>
		<div class="pop" role="dialog" aria-label="Artifact locations">
			<p class="muted intro">Folders dbt wrote run metadata into with <span class="mono">--metadata-dir</span>. loupe only reads them.</p>
			{#each locations as l (l.name)}
				<div class="loc">
					<div class="top">
						<span class="chip">{l.name}</span>
						<span class="mono path ellipsis" title={l.path}>{l.path}</span>
						<button class="ghost rm" onclick={() => remove(l.name)} title="Remove {l.name}; runs already imported stay">Remove</button>
					</div>
					{#if !l.exists}
						<div class="st"><StatusGlyph status="warn" size={10} /> not found, skipped</div>
					{:else if l.lastScanAt}
						<div class="st muted num">
							scanned {formatAge(l.lastScanAt, app.now)}{#if l.lastScan}: {l.lastScan.imported} imported{#if l.lastScan.skippedFiles}, {l.lastScan.skippedFiles} {l.lastScan.skippedFiles === 1 ? 'file' : 'files'} skipped{/if}{/if}
						</div>
						{#if l.lastScan?.firstError}
							<div class="err mono"><StatusGlyph status="error" size={10} /> <span>{l.lastScan.firstError}</span></div>
						{/if}
					{:else}
						<div class="st muted">not scanned yet</div>
					{/if}
				</div>
			{:else}
				<p class="muted">No locations yet.</p>
			{/each}
			<form class="add" onsubmit={(e) => (e.preventDefault(), add())}>
				<input type="text" bind:value={name} placeholder="name" aria-label="Name" aria-invalid={!!name && !validName} spellcheck="false" />
				<button type="button" class="folder" onclick={pick} title={path ?? ''}><span class="ellipsis">{path ?? 'Choose folder'}</span></button>
				<button type="submit" disabled={!path || !validName}>Add</button>
			</form>
			{#if name && !validName}<p class="hint">Use 1 to 24 characters: lowercase letters, digits and dashes.</p>{/if}
			{#if error}<p class="hint err">{error}</p>{/if}
		</div>
	{/if}
</div>

<style>
	.wrap {
		position: relative;
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 30;
	}
	.pop {
		position: absolute;
		right: 0;
		top: 30px;
		width: min(420px, calc(100vw - 32px));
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
	.loc {
		border-top: 1px solid var(--border);
		padding-top: 6px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.top {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.path {
		flex: 1;
	}
	.rm {
		height: 22px;
		padding: 0 6px;
		font-size: var(--fs-12);
	}
	.st,
	.err {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--fs-12);
	}
	.err {
		align-items: baseline;
		overflow-wrap: anywhere;
	}
	.add {
		display: flex;
		gap: 8px;
		border-top: 1px solid var(--border);
		padding-top: 8px;
	}
	.add input {
		width: 90px;
	}
	.folder {
		flex: 1;
		min-width: 0;
		display: flex;
		color: var(--muted);
	}
	.hint {
		color: var(--muted);
	}
	.hint.err {
		color: var(--err);
	}
</style>
