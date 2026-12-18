<script lang="ts">
	import type { YamlRule } from '#lib/api.ts';
	import { nodeHref } from '#lib/paths.ts';

	let { rule, pid }: { rule: YamlRule; pid: number } = $props();
	const suffix = $derived(rule.fields.length > 1 ? ` (${rule.fields.join(', ')})` : rule.fields.length ? `.${rule.fields[0]}` : '');
</script>

{#if rule.target}
	<span class="mono">→
		{#if rule.targetId}
			<a href={nodeHref(pid, rule.targetId, 'columns', rule.fields[0])} onclick={(e) => e.stopPropagation()}>{rule.target}{suffix}</a>
		{:else}
			{rule.target}{suffix}
		{/if}
	</span>
{/if}
