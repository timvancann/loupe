<script lang="ts">
	// Health (changes spec §3): one status line per check, then a section per check with its own
	// Run. Keys: ArrowUp / ArrowDown move over the status lines, Enter jumps to the section, r runs
	// the focused one. Nothing runs on page load.
	import { tick } from 'svelte';
	import { page } from '$app/state';
	import { api, type Diagnostics, type FreshnessHistory, type HealthCheckKind, type HealthState } from '#lib/api.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { formatAge, formatDuration, secondsBetween } from '#lib/format.ts';
	import { listShortcut } from '#lib/keys.ts';
	import { SECTIONS, freshnessLineFrom, sectionOf, statusLines, type Section } from '#lib/health.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import ConnectionSection from '#lib/components/health/ConnectionSection.svelte';
	import FreshnessSection from '#lib/components/health/FreshnessSection.svelte';
	import DriftSection from '#lib/components/health/DriftSection.svelte';
	import DiagnosticsSection from '#lib/components/health/DiagnosticsSection.svelte';
	import Skeleton from '#lib/components/common/Skeleton.svelte';

	const pid = $derived(Number(page.params.id));
	let health = $state.raw<HealthState | null>(null);
	// stored freshness per source and log diagnostics: read-only, so they load with the page
	let history = $state.raw<FreshnessHistory | null>(null);
	let diagnostics = $state.raw<Diagnostics | null>(null);
	let focused = $state<number | null>(null);
	let lineEls: HTMLElement[] = $state([]);

	$effect(() => {
		app.crumbs = [];
	});

	$effect(() => {
		void app.version;
		load(pid);
	});

	// Each part loads on its own: a failing history or Diagnostics read shows in its section and
	// leaves the rest of the page standing.
	let historyError = $state<string | null>(null);
	let diagnosticsError = $state<string | null>(null);

	async function load(id: number) {
		api.getFreshnessHistory(id).then(
			(fh) => {
				if (id === pid) [history, historyError] = [fh, null];
			},
			(e) => {
				if (id === pid) historyError = String(e);
			}
		);
		api.getDiagnostics(id).then(
			(dg) => {
				if (id === pid) [diagnostics, diagnosticsError] = [dg, null];
			},
			(e) => {
				if (id === pid) diagnosticsError = String(e);
			}
		);
		try {
			const h = await api.getHealth(id);
			if (id === pid) health = h;
		} catch (e) {
			app.error(e);
		}
	}

	// healthHref(pid, section) lands on that section
	let jumped = false;
	$effect(() => {
		const hash = page.url.hash.slice(1);
		if (!health || jumped || !hash) return;
		jumped = true;
		tick().then(() => document.getElementById(hash)?.scrollIntoView({ block: 'start' }));
	});

	// the Freshness line follows the source the Freshness section shows (prod by default)
	let freshSource = $state<string | null>(null);
	const shownSource = $derived(freshSource && history?.sources.includes(freshSource) ? freshSource : (history?.defaultSource ?? 'local'));
	const lines = $derived(health ? statusLines(health, freshnessLineFrom(history, shownSource)) : []);
	const running = $derived(health?.running ?? null);
	const runningSection = $derived(running ? sectionOf(running.kind) : null);

	/** The previous result of a section, for "showing results from ..." */
	function ranAt(s: Section): string | null {
		const r = s === 'connection' ? health?.connection : s === 'freshness' ? health?.freshness : health?.drift;
		return r?.ranAt ?? null;
	}

	function canRun(s: Section): boolean {
		if (!health || running) return false;
		return (s === 'drift' || app.dbtReady) && (s !== 'freshness' || health.freshnessConfigured > 0);
	}

	async function runCheck(kind: HealthCheckKind) {
		if (!health || running || (kind !== 'drift' && !app.dbtReady)) return;
		if (kind === 'freshness' && health.freshnessConfigured === 0) return;
		try {
			const id = await api.runHealthCheck(pid, kind);
			if (id != null) app.notify(`Started run #${id}`);
			await load(pid);
		} catch (e) {
			app.error(e);
		}
	}

	async function cancel() {
		if (!running) return;
		try {
			await api.cancelRun(running.runId);
		} catch (e) {
			app.error(e);
		}
	}

	function jump(s: Section) {
		document.getElementById(s)?.scrollIntoView({ block: 'start', behavior: 'smooth' });
	}

	function focusLine(i: number) {
		focused = i;
		lineEls[i]?.focus();
	}

	function onkeydown(e: KeyboardEvent) {
		if (app.paletteOpen || app.switcherOpen || app.shortcutsOpen || !lines.length) return;
		if (lineEls.includes(e.target as HTMLElement)) {
			if (e.defaultPrevented || e.isComposing || e.metaKey || e.ctrlKey || e.altKey || e.key === 'Enter') return;
		} else if (!listShortcut(e)) return;
		if (e.key === 'ArrowDown') focusLine(focused == null ? 0 : Math.min(lines.length - 1, focused + 1));
		else if (e.key === 'ArrowUp') focusLine(focused == null ? 0 : Math.max(0, focused - 1));
		else if (e.key === 'Enter' && focused != null) jump(lines[focused].section);
		else if (e.key === 'r' && focused != null) runCheck(lines[focused].section);
		else return;
		e.preventDefault();
	}

	const focusedSection = $derived(focused != null ? (lines[focused]?.section ?? null) : null);
</script>

<svelte:window {onkeydown} />

<div class="page">
	{#if health}
		<div class="lines" role="group" aria-label="Checks">
			{#each lines as l, i (l.section)}
				<button
					class="line"
					class:on={focused === i}
					bind:this={lineEls[i]}
					onclick={() => ((focused = i), jump(l.section))}
					onfocus={() => (focused = i)}
				>
					<span class="g"><StatusGlyph status={runningSection === l.section ? 'running' : l.glyph} /></span>
					<span class="label">{SECTIONS[i].label}</span>
					<span class="text ellipsis" class:muted={l.glyph === 'none'}>{l.text}</span>
					<span class="age muted num">
						{#if runningSection === l.section}running{:else if l.ranAt}{l.section === 'drift' ? 'catalog' : 'ran'} {formatAge(l.ranAt, app.now)}{/if}
					</span>
				</button>
			{/each}
		</div>
		<p class="note muted">
			Checks run only when you start them and appear in run history. A running check holds the project's dbt lock, so builds wait for it.
			<span class="keys"><kbd>Up</kbd> <kbd>Down</kbd> pick a check, <kbd>Enter</kbd> jumps to it, <kbd>r</kbd> runs it</span>
		</p>

		{#each SECTIONS as s (s.id)}
			<section id={s.id}>
				<div class="h">
					<h2>{s.label}</h2>
					{#if s.id === 'drift'}
						<button onclick={() => runCheck('drift')} disabled={!canRun('drift')} title="Compare the YAML with the current catalog">Recompute{#if focusedSection === 'drift'} <kbd>r</kbd>{/if}</button>
						<button onclick={() => runCheck('catalog')} disabled={!app.dbtReady || !canRun('drift')} title="dbt docs generate --write-catalog">Refresh catalog on {app.targetName}</button>
					{:else}
						<button onclick={() => runCheck(s.id)} disabled={!canRun(s.id)}>Run {s.id} on {app.targetName}{#if focusedSection === s.id} <kbd>r</kbd>{/if}</button>
					{/if}
				</div>
				{#if running && runningSection === s.id}
					{@const prev = ranAt(s.id)}
					<div class="running">
						<StatusGlyph status="running" size={11} />
						<span class="num">
							{#if running.startedAt}Running ({formatDuration(secondsBetween(running.startedAt, null, app.now))}){:else}Queued behind the current run{/if}{prev ? `, showing results from ${formatAge(prev, app.now)}` : ''}
						</span>
						<button onclick={cancel}>Cancel</button>
					</div>
				{/if}
				<div class="body" class:dim={running && runningSection === s.id}>
					{#if s.id === 'connection'}
						<ConnectionSection result={health.connection} />
					{:else if s.id === 'freshness'}
						{#if historyError}<p class="err-note muted">Could not load the freshness history: {historyError}</p>{/if}
					<FreshnessSection {health} {pid} {history} bind:picked={freshSource} />
					{:else}
						<DriftSection result={health.drift} {pid} />
					{/if}
				</div>
			</section>
		{/each}
		<section id="diagnostics">
			<div class="h">
				<h2>Diagnostics</h2>
				<span class="muted">Warnings and errors from run logs of the last 14 days, local and synced, by dbt event code</span>
			</div>
			<div class="body">
				<DiagnosticsSection {diagnostics} {pid} error={diagnosticsError} />
			</div>
		</section>
	{:else}
		<Skeleton rows={8} label="Loading health checks" />
	{/if}
</div>

<style>
	.page {
		flex: 1;
		overflow-y: auto;
		padding: 16px 24px 24px;
	}
	.lines {
		border-top: 1px solid var(--border);
	}
	.line {
		display: grid;
		grid-template-columns: 16px 90px minmax(0, 1fr) auto;
		align-items: center;
		gap: 8px;
		width: 100%;
		height: var(--row);
		border: none;
		border-bottom: 1px solid var(--border-subtle);
		border-radius: 0;
		background: none;
		text-align: left;
		padding: 0 8px;
	}
	.line.on {
		background: var(--selected);
		box-shadow: inset 3px 0 var(--accent);
	}
	.age {
		font-size: var(--fs-12);
	}
	.note {
		font-size: var(--fs-12);
		margin: 8px 0 16px;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 12px;
	}
	section {
		margin-top: 24px;
		scroll-margin-top: 8px;
	}
	.h {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 8px;
	}
	.h h2 {
		margin-right: 8px;
	}
	.running {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 8px;
	}
	.dim {
		opacity: 0.6;
	}
</style>
