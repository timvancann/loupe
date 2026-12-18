<script lang="ts">
	import DefinitionDiff from './DefinitionDiff.svelte';
	import type { BuildCheck, BuildWhich, ChangeSet } from '#lib/api.ts';
	import { estimateText, recommendation, states } from '#lib/buildPlan.ts';
	import { runHref } from '#lib/paths.ts';

	let { set, pid, disabled, confirming, target, build, withFlags }: {
		set: ChangeSet; pid: number; disabled: boolean; confirming: BuildWhich | null; target: string;
		build: (which: BuildWhich) => void; withFlags: (cmd: string) => string;
	} = $props();

	let comparing = $state.raw<BuildCheck | null>(null);
	const advice = $derived(recommendation(set));
	const names = $derived(new Map(set.roots.map(n => [n.uniqueId, n.name])));
	const verified = $derived(set.plan.checks.filter(c => c.state === 'verified').length);
	const choices = $derived([
		{ which: 'outstanding', label: 'Outstanding', cmd: advice.pending < set.plan.checks.length ? set.plan.command : null },
		{ which: 'changed', label: 'Changed', cmd: set.command.changed },
		{ which: 'impacted', label: 'Impacted (includes changed)', cmd: set.impact.length ? set.command.impacted : null }
	] as const);
</script>

<details>
	<summary>Build plan <span class="muted">{verified} of {set.plan.checks.length} verified</span></summary>
	<div class="body">
		<p>{advice.reason}</p>
		<details>
			<summary>Verification by model</summary>
			{#each set.plan.checks as check}
				<div class="check">
					<span class="mono ellipsis" title={check.uniqueId}>{names.get(check.uniqueId)}</span>
					{#if check.causes.length && check.runId != null}
						<button class="ghost small" onclick={() => comparing = check}>
							{check.causes[0] === check.uniqueId ? 'Definition' : check.causes[0].startsWith('test.') ? 'Test' : 'Upstream'} changed · View diff
						</button>
					{:else}
						<span>{states[check.state]}</span>
					{/if}
					{#if check.runId != null}<a href={runHref(pid, check.runId)}>#{check.runId}</a>{/if}
				</div>
			{/each}
			<p class="muted">Verified means the latest local build matches current definitions and passed all attached data tests in that build. Upstream table contents can still differ. Verification is unavailable when a run snapshot or dependency is missing. These models stay in the outstanding build.</p>
		</details>
		{#each choices as choice}
			{#if choice.cmd}
				{@const count = choice.which === 'outstanding' ? advice.pending : choice.which === 'changed' ? set.plan.checks.length : set.impact.length}
				<div class="option">
					<span>{choice.label}{#if advice.which === choice.which} <strong>Recommended</strong>{/if}</span>
					<span class="num muted">{estimateText(set.plan[choice.which])}</span>
					<button class="small" {disabled} onclick={() => build(choice.which)}>
						Build {count} {choice.which} on {target}{confirming === choice.which ? ', click again to start' : ''}
					</button>
					<code>dbt {withFlags(choice.cmd)}</code>
				</div>
			{/if}
		{/each}
		<p class="muted">Successful task medians from up to 20 local runs on this target, from parallel to serial execution. Excludes startup and tasks without timings.</p>
	</div>
</details>

{#if comparing}
	<DefinitionDiff {pid} check={comparing} name={names.get(comparing.uniqueId) ?? comparing.uniqueId} close={() => comparing = null} />
{/if}

<style>
	details { font-size: var(--fs-12); }
	summary { cursor: pointer; width: fit-content; padding: 3px 0; }
	summary span, strong { margin-left: 8px; }
	.body { max-height: 32vh; overflow: auto; padding: 0 12px; border-left: 2px solid var(--border); }
	p { margin: 6px 0; }
	.option, .check { display: flex; align-items: center; gap: 8px 16px; flex-wrap: wrap; padding: 5px 0; border-top: 1px solid var(--border); }
	.check .mono { flex: 1; min-width: 100px; }
	code { flex-basis: 100%; overflow-wrap: anywhere; color: var(--muted); }
</style>
