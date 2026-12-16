<script lang="ts">
	// One changed file's diff against the change set's git base, beside the list. Read-only.
	// Reloads when the set is recomputed (`version`), so a save shows up here too.
	import { api, type FileDiff } from '#lib/api.ts';
	import { diffStat, headerNote, parseDiff } from '#lib/diff.ts';

	let { pid, path, version, onclose }: { pid: number; path: string; version: string; onclose: () => void } = $props();

	/** rows rendered at most; the rest is one line saying so */
	const MAX_ROWS = 5000;

	let diff = $state.raw<FileDiff | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		const [id, p] = [pid, path];
		void version;
		let alive = true;
		error = null;
		api.getFileDiff(id, p).then(
			(d) => alive && (diff = d),
			(e) => alive && ((error = String(e)), (diff = null))
		);
		return () => {
			alive = false;
		};
	});

	const current = $derived(diff && diff.file.path === path ? diff : null);
	const rows = $derived(current ? parseDiff(current.text) : []);
	const stat = $derived(diffStat(rows));
	const note = $derived.by(() => {
		if (!current) return null;
		if (current.binary) return 'Binary file, no text diff.';
		if (rows.length) return null;
		return headerNote(current.text) ?? 'No content changes against the base.';
	});
</script>

<aside class="panel" aria-label="Diff of {path}">
	<header>
		<span class="mono ellipsis" title={current?.file.oldPath ? `${current.file.oldPath} to ${path}` : path}>
			{current?.file.oldPath ? `${current.file.oldPath} → ${path}` : path}
		</span>
		{#if rows.length}<span class="num stat"><span class="add">+{stat.added}</span> <span class="del">−{stat.removed}</span></span>{/if}
		{#if current}<span class="muted mono">vs {current.base}</span>{/if}
		<button class="close" onclick={onclose} title="Close (Esc)" aria-label="Close the diff">×</button>
	</header>
	<div class="body">
		{#if error}
			<p class="msg">{error}</p>
		{:else if !current}
			<p class="msg muted">Loading the diff</p>
		{:else if note}
			<p class="msg muted">{note}</p>
		{:else}
			<table class="mono">
				<tbody>
					{#each rows.slice(0, MAX_ROWS) as r, i (i)}
						{#if r.kind === 'hunk'}
							<tr class="hunk"><td class="ln"></td><td class="ln"></td><td class="code muted">{r.text || '...'}</td></tr>
						{:else}
							<tr class={r.kind}>
								<td class="ln">{r.old ?? ''}</td>
								<td class="ln">{r.new ?? ''}</td>
								<td class="code"><span class="sign" aria-hidden="true">{r.kind === 'add' ? '+' : r.kind === 'del' ? '-' : ' '}</span>{r.text}</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
			{#if rows.length > MAX_ROWS || current.truncated}
				<p class="msg muted">The diff is too long to show in full here.</p>
			{/if}
		{/if}
	</div>
</aside>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		border-left: 1px solid var(--border);
		background: var(--bg);
	}
	header {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 32px;
		padding: 0 8px 0 12px;
		border-bottom: 1px solid var(--border);
		white-space: nowrap;
		font-size: var(--fs-12);
	}
	header > .mono:first-child {
		flex: 1;
		min-width: 0;
	}
	.stat .add {
		color: var(--ok);
	}
	.stat .del {
		color: var(--err);
	}
	.close {
		border: none;
		background: none;
		font-size: var(--fs-15);
		line-height: 1;
		padding: 2px 6px;
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
	.msg {
		margin: 12px;
	}
	table {
		border-collapse: collapse;
		width: 100%;
		font-size: var(--fs-12);
		line-height: 18px;
	}
	td {
		padding: 0;
		vertical-align: top;
	}
	.ln {
		width: 1%;
		min-width: 36px;
		padding: 0 6px;
		text-align: right;
		color: var(--muted);
		user-select: none;
	}
	.code {
		white-space: pre;
		padding-right: 12px;
	}
	.sign {
		display: inline-block;
		width: 14px;
		color: var(--muted);
		user-select: none;
	}
	tr.add {
		background: color-mix(in srgb, var(--ok) 14%, var(--bg));
	}
	tr.del {
		background: color-mix(in srgb, var(--err) 14%, var(--bg));
	}
	tr.hunk {
		background: color-mix(in srgb, var(--raised) 60%, var(--bg));
	}
	tr.hunk td {
		padding-top: 2px;
		padding-bottom: 2px;
	}
</style>
