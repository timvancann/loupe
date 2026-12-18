<script lang="ts">
	// The "How this compares" popover (ruling 19): where a git base differs from a checkout (D3),
	// what is left out (D4), and the .env defer caveat (ruling 6).
	import { onDismiss } from '#lib/dismiss.ts';
	let open = $state(false);
	$effect(() => onDismiss(() => (open = false)));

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
	<button class="ghost" aria-expanded={open} onclick={() => (open = !open)}>How this compares</button>
	{#if open}
		<div class="backdrop" role="presentation" onclick={() => (open = false)}></div>
		<div class="pop" role="dialog" aria-label="How Changes compares">
			<h3>Uncommitted and Branch</h3>
			<p>loupe parses the base commit from <span class="mono">git archive</span> in its own cache, never in your project. That differs from a real checkout:</p>
			<ul>
				<li>gitignored or generated models and seeds show as new;</li>
				<li>Git LFS seeds are pointer files;</li>
				<li>submodules and <span class="mono">export-ignore</span> paths are missing.</li>
			</ul>
			<h3>Production</h3>
			<p>Compares with the production <span class="mono">manifest.json</span> in the defer folder. Changes merged to main since you branched show too, so after pulling, models others changed appear here. Older than 24 h, the manifest gets a warning.</p>
			<h3>My dev</h3>
			<p>loupe keeps a manifest of what is in your dev schema. After each build or run in loupe on the project's target (not <span class="mono">--empty</span>), the models, seeds and snapshots it built successfully replace their old entries, also when other nodes failed; the rest stay as they were. Models you never built from loupe show as new. Tests and macros are always compared as they are now. After pulling main, My dev shows what is stale in dev. Builds from it still defer to production, never to this manifest.</p>
			<h3>Compare with prod</h3>
			<p>On Production and My dev, a changed table, incremental or snapshot you built from loupe can be compared with its prod table. loupe matches rows on the model's key (a <span class="mono">primary_key</span> constraint, the <span class="mono">unique_key</span> config, or <span class="mono">unique</span> and <span class="mono">not_null</span> tests):</p>
			<ul>
				<li><b>added</b>: keys only in dev; <b>removed</b>: keys only in prod;</li>
				<li><b>changed</b>: keys in both where at least one shared column differs (NULL equals NULL). Retyped columns are not compared value by value.</li>
			</ul>
			<p>Above 10 million prod rows, both sides read the same 10% of keys. Those counts are of the sample, with an estimate for the whole table marked "about"; row counts are always full.</p>
			<p>Rows with a NULL key can't be matched; they are counted apart and left out. If a key occurs more than once on either side, the key is not unique, so loupe shows only counts, nulls and distinct values.</p>
			<p>A column that changes on every build, like <span class="mono">updated_at</span> or a load timestamp, makes every row "changed". Ignore it in the panel, then compare again.</p>
			<h3>Left out</h3>
			<p>Changes to YAML declarations, including constraints and relationship tests, appear on the model that owns them. Open the YAML path or the YAML link beside the SQL file to review the Git diff. The Tests column shows the latest local results. A node whose tests fail counts as failing. Unit tests, semantic models, metrics and functions are not compared in this version.</p>
			<h3>Defer</h3>
			<p>With a production manifest set, builds can defer to it on every base. "With defer" next to the build buttons starts on when defer is on in the command bar, and you can change it per build. <span class="mono">DBT_DEFER</span> or <span class="mono">DBT_STATE</span> in the project's <span class="mono">.env</span> can still make dbt defer.</p>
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
		width: min(380px, calc(100vw - 32px));
		max-height: calc(100vh - 140px);
		overflow-y: auto;
		padding: 4px 12px 8px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 31;
		font-size: var(--fs-12);
	}
	h3 {
		font-size: var(--fs-12);
		font-weight: 600;
		margin: 8px 0 2px;
	}
	p {
		margin: 0 0 4px;
	}
	ul {
		margin: 0 0 4px;
		padding-left: 16px;
	}
</style>
