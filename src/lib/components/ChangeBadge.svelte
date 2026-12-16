<script lang="ts">
	// Changes spec D8: a git-style change marker as a coloured mono letter (A, M, D, R; see `.git`
	// in app.css). The letter carries the meaning; the tooltip says what it compares with.
	import type { ChangeBaseKind, ChangeKind } from '#lib/api.ts';
	import { badgeText, badgeTitle } from '#lib/changes.ts';

	let { change, base }: { change: ChangeKind; base: ChangeBaseKind } = $props();
	const text = $derived(badgeText(change));
</script>

<span class="badge git {text}" title={badgeTitle(change, base)} aria-label={badgeTitle(change, base)}>{text}</span>

<style>
	.badge {
		flex: none;
		line-height: 1;
	}
</style>
