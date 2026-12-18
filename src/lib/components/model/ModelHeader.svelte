<script lang="ts">
	import { api, type HealthState, type NodeDetail } from '#lib/api.ts';
	import { changes } from '#lib/stores/changes.svelte.ts';
	import { healthChips } from '#lib/health.ts';
	import { healthHref, runResultHref } from '#lib/paths.ts';
	import { failureLine } from '#lib/runs.ts';
	import ChangeBadge from '#lib/components/ChangeBadge.svelte';
	import type { Scope, Verb } from '#lib/keys.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge, formatDuration } from '#lib/format.ts';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import { nodeGlyph } from '#lib/status.ts';
	import RunMenu from './RunMenu.svelte';

	let { node, onrun, onopen, oncopy }: { node: NodeDetail; onrun: (v: Verb, s: Scope) => void; onopen: () => void; oncopy: () => void } = $props();

	const live = $derived(app.liveStatus(node.uniqueId));
	const testsPassed = $derived(node.tests.filter((t) => t.status === 'pass').length);
	const testsRun = $derived(node.tests.filter((t) => t.status).length);
	const testsFailing = $derived(node.tests.filter((t) => t.status === 'fail' || t.status === 'error').length);
	// What went wrong in the latest error or warning, linked to that run's result.
	const firstLine = $derived(
		!live && node.latest && ['error', 'fail', 'warn', 'runtime error'].includes(node.latest.status) ? failureLine(node.latest) || null : null
	);
	const documented = $derived(node.columns.filter((c) => c.description.trim()).length);
	const runnable = $derived(['model', 'seed', 'snapshot', 'source'].includes(node.resourceType));
	const build = $derived(app.builds[node.uniqueId]);
	const badge = $derived(changes.badge(app.projectId, node.uniqueId));

	// Health chips: only real breakage from the stored results (never runs a check)
	let health = $state.raw<HealthState | null>(null);
	// a failed health read must not look like "nothing broken"
	let healthError = $state<string | null>(null);
	$effect(() => {
		void app.version;
		const pid = app.projectId;
		if (pid != null)
			api.getHealth(pid).then(
				(h) => pid === app.projectId && ((health = h), (healthError = null)),
				(e) => pid === app.projectId && ((health = null), (healthError = String(e)))
			);
	});
	const chips = $derived(healthChips(health, node.uniqueId));
</script>

<header>
	<div class="top">
		<h1 class="ellipsis"><TypeGlyph type={node.resourceType} {live} size={14} /> <span class="ellipsis">{node.name}</span>{#if badge}<ChangeBadge change={badge.change} base={badge.base} />{/if}</h1>
		<div class="actions">
			{#if runnable}<RunMenu {onrun} />{/if}
			{#if node.path}<button onclick={onopen} title="Open in Zed (e)">Open in Zed</button>{/if}
		</div>
	</div>
	<div class="line wrap">
		<span class="chip">{node.materialized ?? node.resourceType}</span>
		{#if node.access}<span class="chip" title="Access">{node.access}</span>{/if}
		{#if node.contractEnforced != null}<span class="chip" title="Model contract">contract {node.contractEnforced ? 'enforced' : 'not enforced'}</span>{/if}
		{#if node.version}
			<span class="chip" title="Model version">v{node.version}{node.latestVersion === node.version ? ', latest' : node.latestVersion ? `, latest is v${node.latestVersion}` : ''}</span>
		{/if}
		{#if node.group}<span class="chip" title="Group">group {node.group}</span>{/if}
		{#if node.owner}<span class="chip" title={node.group ? 'Owner, from meta.owner or the group' : 'Owner, from meta.owner'}>owner {node.owner}</span>{/if}
		{#if node.relation}
			<button class="ghost rel mono" onclick={oncopy} title="Copy relation name (c)">{node.relation}</button>
		{/if}
		<!-- the status, its duration and age wrap as one group -->
		{#if live}
			<span class="stgroup">
				<span class="st"><StatusGlyph status={nodeGlyph(live, node.resourceType)} /> {live}</span>
				<span class="muted">in the current local run</span>
			</span>
		{:else if node.latest}
			<span class="stgroup">
				<span class="st"><StatusGlyph status={nodeGlyph(node.latest.status, node.resourceType)} /> {node.resourceType === 'source' && node.latest.status === 'warn' ? 'stale (warn)' : node.resourceType === 'source' && node.latest.status === 'error' ? 'stale (error)' : node.latest.status}</span>
				<span class="muted">{build?.state === 'current' && build.runId === node.latest.runId && !build.failed ? 'built locally' : 'local'}</span>
				<span class="num">{formatDuration(node.latest.executionTime)}</span>
				<span class="muted">{formatAge(node.latest.completedAt, app.now)}</span>
			</span>
		{:else if runnable}
			<span class="muted">not run locally yet</span>
		{/if}
		{#if build && !live}
			{#if build.failed && !['error', 'fail', 'runtime error'].includes(node.latest?.status ?? '')}
				<span class="failed">Latest build failed</span>
			{/if}
			{#if build.state === 'modified' || build.state === 'upstream'}
				<button class="chip stale" title="Preview results may differ from the built relation. Compare with last successful build"
					onclick={() => app.comparing = { uniqueId: node.uniqueId, name: node.name }}>
					{build.state === 'modified' ? 'Modified' : 'Upstream changed'} since build · {formatAge(build.at, app.now)}
				</button>
			{:else if build.state === 'never' && node.latest}
				<span class="muted">No successful build on this target</span>
			{:else if build.state === 'unavailable'}
				<span class="muted">Build comparison unavailable</span>
			{/if}
		{/if}
		{#each chips as c (c.text)}
			<a class="chip health" href={healthHref(app.projectId ?? 0, c.section)}><StatusGlyph status={c.glyph} size={10} /> {c.text}</a>
		{/each}
		{#if healthError}
			<span class="chip health ellipsis unavailable" title={healthError}><StatusGlyph status="error" size={10} /> health unavailable: {healthError}</span>
		{/if}
	</div>
	{#if firstLine && node.latest}
		{#if node.latest.runId != null}
			<a class="errline mono ellipsis" data-kind={node.latest.status === 'warn' ? 'warn' : 'error'} href={runResultHref(app.projectId ?? 0, node.latest.runId, node.uniqueId)} title={node.latest.message}
				>{firstLine}</a
			>
		{:else}
			<span class="errline mono ellipsis" data-kind={node.latest.status === 'warn' ? 'warn' : 'error'} title={node.latest.message}>{firstLine}</span>
		{/if}
	{/if}
	<div class="line muted">
		{#if node.tests.length}
			{#if testsFailing}
				<span class="num testsfail"><StatusGlyph status="fail" size={10} /> tests {testsPassed}/{node.tests.length}, {testsFailing} failing</span>
			{:else}
				<span class="num">tests {testsRun ? `${testsPassed}/${node.tests.length}` : `${node.tests.length} not run`}</span>
			{/if}
		{/if}
		{#if node.columns.length}<span class="num">documented {documented}/{node.columns.length} cols</span>{/if}
		{#if node.tags.length}<span>tags: {node.tags.join(', ')}</span>{/if}
		{#if node.path}<span class="mono path ellipsis">{node.path}</span>{/if}
	</div>
</header>

<style>
	.failed { color: var(--err); }
	.stale { color: var(--warn); cursor: pointer; }
	.stale:hover { text-decoration: underline; }
	header {
		padding: 12px 16px 8px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.top {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	h1 {
		flex: 1;
		font-size: var(--fs-18);
		font-weight: 600;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.actions {
		display: flex;
		gap: 8px;
		flex: none;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 22px;
		min-width: 0;
	}
	.line.wrap {
		flex-wrap: wrap;
		row-gap: 4px;
	}
	.rel {
		height: 22px;
		padding: 0 4px;
		color: var(--text);
	}
	.stgroup {
		display: inline-flex;
		align-items: center;
		gap: 12px;
		white-space: nowrap;
	}
	.st {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.path {
		margin-left: auto;
	}
	.errline {
		display: block;
		max-width: 100%;
		font-size: var(--fs-12);
	}
	.errline[data-kind='error'] {
		color: var(--err);
	}
	.errline[data-kind='warn'] {
		color: var(--warn);
	}
	.testsfail {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--err);
	}
	.health {
		gap: 4px;
		color: var(--text);
	}
	.health:hover {
		background: var(--raised);
		text-decoration: none;
	}
	.unavailable {
		max-width: 48ch;
	}
	.unavailable:hover {
		background: none;
	}
</style>
