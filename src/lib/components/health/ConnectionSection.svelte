<script lang="ts">
	// dbt debug --connection: ok or failed, target, adapter, dbt's message; the log tail on failure.
	import type { ConnectionPayload, HealthResult } from '#lib/api.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { result }: { result: HealthResult<ConnectionPayload> | null } = $props();
</script>

{#if result}
	{@const p = result.payload}
	<div class="line">
		<span class="st"><StatusGlyph status={result.status} /> {result.status === 'success' ? 'ok' : 'failed'}</span>
		{#if p.target}<span><span class="muted">target</span> <span class="mono">{p.target}</span></span>{/if}
		{#if p.adapter}<span><span class="muted">adapter</span> <span class="mono">{p.adapter}</span></span>{/if}
	</div>
	<p class="mono msg">{p.message}</p>
	{#if p.logTail?.length}
		<details open={result.status === 'error'}>
			<summary>Last {p.logTail.length} log lines</summary>
			<pre class="mono">{p.logTail.join('\n')}</pre>
		</details>
	{/if}
{:else}
	<p class="muted">Not run yet. Run checks that dbt can reach the warehouse with the current target.</p>
{/if}

<style>
	.line {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.st {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	p {
		margin: 4px 0;
	}
	.msg {
		overflow-wrap: anywhere;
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
</style>
