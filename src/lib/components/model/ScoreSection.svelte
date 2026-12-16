<script lang="ts">
	// dbt-score for one node: the score, the rules that aren't OK, the passing ones folded away.
	// Collapsed to its heading when every rule passes. A rule that raised (ERR) is dbt-score failing,
	// not a finding about the model, so it shows apart as "dbt-score failed: <message>".
	import type { NodeScore } from '#lib/api.ts';
	import { formatScore, scoreRuleStatus } from '#lib/format.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';

	let { score }: { score: NodeScore } = $props();
	let showPassing = $state(false);
	let open = $state<boolean | null>(null);
	const crashed = $derived(score.rules.filter((r) => r.errored));
	const findings = $derived(score.rules.filter((r) => !r.ok && !r.errored));
	const passing = $derived(score.rules.filter((r) => r.ok));
	/** collapsed only when every rule passes; the user's toggle wins */
	const expanded = $derived(open ?? score.rules.some((r) => !r.ok));
</script>

<h2 class="head">
	<button class="ghost toggle head-btn" aria-expanded={expanded} onclick={() => (open = !expanded)}>
		<span class="caret" class:open={expanded} aria-hidden="true">&#9656;</span>
		dbt-score
	</button>
	<span class="num score" class:bad={score.failing}>{formatScore(score.score)}</span>
	<StatusGlyph status={score.failing ? 'fail' : findings.length ? 'warn' : 'pass'} />
	<span class="muted st">{score.failing ? 'below threshold' : findings.length ? `${findings.length} to look at` : 'all rules pass'}</span>
</h2>
{#each crashed as r (r.id)}
	<!-- dbt-score itself broke, not the model: a tool error, apart from the rule results -->
	<p class="crash" title={r.id}>
		<StatusGlyph status="warn" />
		<span class="chip">tool error</span>
		<span class="mono">dbt-score failed: {r.message ?? `rule ${r.name} raised an error`}</span>
	</p>
{/each}
{#if expanded}
	<ul>
		{#each findings as r (r.id)}
			<li>
				<StatusGlyph status={scoreRuleStatus(r.result)} />
				<span class="mono name ellipsis" title={r.id}>{r.name}</span>
				{#if r.severity}<span class="muted sev">{r.severity}</span>{/if}
			</li>
			{#if r.message}<li class="msg mono muted">{r.message}</li>{/if}
		{/each}
		{#if passing.length}
			<li>
				<button class="ghost toggle" aria-expanded={showPassing} onclick={() => (showPassing = !showPassing)}>
					<span class="caret" class:open={showPassing}>&#9656;</span> {passing.length} rule{passing.length === 1 ? ' passes' : 's pass'}
				</button>
			</li>
			{#if showPassing}
				{#each passing as r (r.id)}
					<li>
						<StatusGlyph status="pass" />
						<span class="mono name ellipsis muted" title={r.id}>{r.name}</span>
					</li>
				{/each}
			{/if}
		{/if}
	</ul>
{/if}

<style>
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 6px;
	}
	.head-btn {
		font: inherit;
		font-weight: inherit;
		color: var(--text);
	}
	.score {
		font-weight: 600;
	}
	.score.bad {
		color: var(--err);
	}
	.st {
		font-weight: 400;
		font-size: var(--fs-13);
	}
	.crash {
		display: flex;
		align-items: baseline;
		gap: 6px;
		margin: 0 0 8px;
		font-size: var(--fs-12);
		color: var(--muted);
		overflow-wrap: anywhere;
	}
	.crash .chip {
		flex: none;
		font-size: var(--fs-11);
	}
	ul {
		list-style: none;
		margin: 0 0 20px;
		padding: 0;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		height: var(--row);
		min-width: 0;
	}
	.name {
		flex: 0 1 auto;
		min-width: 0;
	}
	.sev {
		flex: none;
		font-size: var(--fs-12);
	}
	li.msg {
		display: block;
		height: auto;
		padding: 0 0 6px 20px;
		font-size: var(--fs-12);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.toggle {
		padding: 0 4px;
		margin-left: -4px;
		height: 22px;
		color: var(--muted);
	}
	.caret {
		display: inline-block;
		font-size: var(--fs-11);
		transition: transform 0.1s;
	}
	.caret.open {
		transform: rotate(90deg);
	}
</style>
