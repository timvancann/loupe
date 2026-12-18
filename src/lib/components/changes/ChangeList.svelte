<script lang="ts">
	// The Changed section and the impact by depth as one list of fixed-height rows, windowed above
	// 200 rows like the result grid. The node menu works on every row that is still a node.
	import type { ChangeBaseKind, ChangeSet } from '#lib/api.ts';
	import type { TestCounts } from '#lib/api.ts';
	import { depthSummary, rows as buildRows, testsCell, windowRange, type Chip } from '#lib/changes.ts';
	import {
		CHANGED_TITLE,
		UNSUPPORTED,
		colsText,
		compareRows,
		compareTitle,
		footerText,
		ignoredText,
		keyedText,
		mismatchPct,
		profileText,
		rowsText,
		staleText,
		unmatchedText,
		type CompareView
	} from '#lib/compare.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { firstCause } from '#lib/runs.ts';
	import { nodeHref } from '#lib/paths.ts';
	import { nodeMenu } from '#lib/contextMenu.svelte.ts';
	import StatusGlyph from '#lib/components/common/StatusGlyph.svelte';
	import TypeGlyph from '#lib/components/common/TypeGlyph.svelte';
	import ColumnImpact from './ColumnImpact.svelte';
	import ChangeBadge from '#lib/components/ChangeBadge.svelte';

	let { set, pid, base, chip, openDepths, filesOpen = $bindable(false), dim = false, diffPath = null, compare = null, ontoggle, onfile }: {
		set: ChangeSet;
		pid: number;
		base: ChangeBaseKind;
		chip: Chip | null;
		openDepths: ReadonlySet<number>;
		filesOpen?: boolean;
		dim?: boolean;
		/** the file whose diff is open */
		diffPath?: string | null;
		/** Compare with prod (Production and My dev bases with a production manifest) */
		compare?: CompareView | null;
		ontoggle: (depth: number) => void;
		/** opens a file's diff; only paths git reported (git bases) */
		onfile: (path: string) => void;
	} = $props();

	const diffable = $derived(new Set(set.files.map((f) => f.path)));

	const ROW = 28;
	let scrollTop = $state(0);
	let height = $state(600);
	const list = $derived(buildRows(set, chip, openDepths, filesOpen, compare ? (n) => compareRows(compare.nodes.get(n.uniqueId), compare.open.has(n.uniqueId)) : undefined));
	const range = $derived(windowRange(list.length, scrollTop, height, ROW));
	const slice = $derived(list.slice(range[0], range[1]));

	const statusText = (s: string | null) => s ?? 'not run';
</script>

{#snippet testsOf(c: TestCounts)}
	{@const t = testsCell(c)}
	<span class="st tests" title={t.title}>{#if t.status}<StatusGlyph status={t.status} size={12} />{/if}<span class:muted={t.muted}>{t.text}</span></span>
{/snippet}

<div class="scroll" class:dim bind:clientHeight={height} onscroll={(e) => (scrollTop = (e.currentTarget as HTMLElement).scrollTop)}>
	<div class="list" style:height="{list.length * ROW}px">
		<div class="win" style:transform="translateY({range[0] * ROW}px)">
			{#each slice as r, i (range[0] + i)}
				{#if r.kind === 'heading'}
					{#if r.label === 'Downstream'}
						<div class="row impact head"><span>{r.label}</span><span>Materialization</span><span>Status</span><span>Tests</span><span>Via</span><span></span></div>
					{:else}
						<div class="row head changed">
							<span>{r.label}</span>
							{#key set}<ColumnImpact roots={set.roots} {pid} {compare} />{/key}
						</div>
					{/if}
				{:else if r.kind === 'root'}
					{@const n = r.node}
					{@const gone = n.change === 'deleted' || n.change === 'disabled'}
					{@const pathText = n.renamedFrom ? `${n.renamedFrom} → ${n.path ?? ''}` : (n.path ?? '')}
					{@const yaml = (n.yamlPaths ?? []).filter(p => p !== n.path)}
					{@const sqlDiff = n.path && diffable.has(n.path)}
					{@const showPath = sqlDiff || n.renamedFrom || !yaml.length || base === 'production' || base === 'myDev'}
					<div class="row root" class:cmp={!!compare} use:nodeMenu={gone ? null : n}>
						<ChangeBadge change={n.change} {base} />
						<span class="name ellipsis">
							<TypeGlyph type={n.resourceType} live={app.liveStatus(n.uniqueId)} />
							{#if gone}<span class="gone">{n.name}</span>{:else}<a href={nodeHref(pid, n.uniqueId)}>{n.name}</a>{/if}
						</span>
						<span class="paths">
							{#if sqlDiff}
								<button class="path mono ellipsis" class:sel={diffPath === n.path} title="Show the diff of {n.path}" onclick={() => onfile(n.path!)}>{pathText}</button>
							{:else if showPath}
								<span class="mono muted ellipsis" title={n.renamedFrom ? `${n.renamedFrom} to ${n.path}` : (n.path ?? '')}>{pathText}</span>
							{/if}
							{#each yaml as path, i}
								{@const label = showPath ? (yaml.length > 1 ? `YAML ${i + 1}` : 'YAML') : path}
								{#if diffable.has(path)}
									<button class="path mono ellipsis" class:sel={diffPath === path} title="Show the diff of {path}" onclick={() => onfile(path)}>{label}</button>
								{:else}
									<span class="mono muted ellipsis" title={path}>{label}</span>
								{/if}
							{/each}
						</span>
						<span class="st">
							{#if n.change === 'deleted'}<span class="muted">deleted</span>
							{:else if n.change === 'disabled'}<span class="muted">disabled</span>
							{:else}<StatusGlyph status={n.latestStatus ?? 'never'} /> <span class:muted={!n.latestStatus}>{statusText(n.latestStatus)}</span>{/if}
						</span>
						{#if gone}<span></span>{:else}{@render testsOf(n.tests)}{/if}
						{#if compare}
							{@const d = compare.nodes.get(n.uniqueId)}
							<span class="cmpcell">
								{#if !d}
									<span></span>
								{:else if d.phase !== 'idle'}
									<StatusGlyph status="running" size={11} />
									<span>{d.phase === 'running' ? 'Comparing' : 'Queued'}</span>
									<button class="small" onclick={() => compare.oncancel(n.uniqueId)}>Cancel</button>
								{:else if d.blocked === UNSUPPORTED}
									<span></span>
								{:else if d.blocked}
									<span class="muted ellipsis" title={d.blockedDetail ?? d.blocked}>{d.blocked}</span>
								{:else}
									<button class="small" title={compareTitle(d)} onclick={() => compare.oncompare(n.uniqueId)}>{d.result ? 'Compare with prod again' : 'Compare with prod'}</button>
								{/if}
							</span>
						{/if}
					</div>
				{:else if r.kind === 'cmpSummary'}
					{@const d = r.node}
					{@const s = d.result}
					<div class="row cmpsum">
						{#if d.error}
							<span class="cmpline" title={d.error}><StatusGlyph status="error" size={11} /> <span class="ellipsis">Compare failed: {firstCause(d.error)}</span></span>
						{:else if d.cancelled && !s}
							<span class="cmpline muted"><StatusGlyph status="skipped" size={11} /> Compare cancelled</span>
						{:else if s}
							{@const res = s.result}
							{@const stale = staleText(s, app.now)}
							{#snippet summary()}
								<span class="num">{rowsText(res)}</span>
								{#if colsText(res)}<span class="num">{colsText(res)}</span>{/if}
								{#if keyedText(res)}<span class="num" title={CHANGED_TITLE}>{keyedText(res)}</span>{:else if unmatchedText(res)}<span class="muted">{unmatchedText(res)}</span>{/if}
								{#if ignoredText(res)}<span class="muted">{ignoredText(res)}</span>{/if}
								{#if stale}<span class="chip stalechip" title={s.stale}><StatusGlyph status="stale" size={10} /> {stale}</span>{/if}
								{#if d.cancelled}<span class="muted">(last compare cancelled)</span>{/if}
							{/snippet}
							{#if r.expandable}
								<button class="cmptoggle" aria-expanded={r.open} onclick={() => compare?.ontoggle(d.uniqueId)} title={r.open ? 'Hide the details' : 'Show the details per column'}>
									<svg class="chev" class:open={r.open} width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2l3 3-3 3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
									{@render summary()}
								</button>
							{:else}
								<span class="cmptoggle flat">{@render summary()}</span>
							{/if}
						{/if}
					</div>
				{:else if r.kind === 'cmpLine'}
					<div class="row cmpdetail"><span class="ellipsis" class:muted={r.muted} title={r.text}>{r.text}</span></div>
				{:else if r.kind === 'cmpKeys'}
					<div class="row cmpdetail cmpbtns">
						{#if r.result.added}<button class="small" title="Opens a query for the rows whose key is only in dev, in the SQL workbench" onclick={() => compare?.ondrill(r.uid, { kind: 'added' })}>Show added keys</button>{/if}
						{#if r.result.removed}<button class="small" title="Opens a query for the rows whose key is only in prod, in the SQL workbench" onclick={() => compare?.ondrill(r.uid, { kind: 'removed' })}>Show removed keys</button>{/if}
					</div>
				{:else if r.kind === 'cmpHead'}
					<div class="row cmpdetail cmpcols head">
						<span>Column</span>
						{#if r.keyed}<span class="num">Mismatches{r.sampled ? ' (sampled)' : ''}</span><span class="num">Share of matched rows</span><span></span>{:else}<span class="cmpspan">Prod to dev</span><span></span>{/if}
					</div>
				{:else if r.kind === 'cmpCol'}
					{@const c = r.column}
					{@const ignore = () => compare?.onignore(r.uid, c.name, true)}
					<div class="row cmpdetail cmpcols">
						<span class="mono ellipsis" title={c.prodName && c.prodName !== c.name ? `${c.name} (prod: ${c.prodName})` : c.name}>{c.name}</span>
						{#if r.result.key.length}
							{#if c.mismatches == null}
								<span class="muted cmpspan">retyped, not compared value by value</span><span></span>
							{:else}
								<span class="num">{c.mismatches.toLocaleString('en-US')}</span>
								<span class="num muted">{mismatchPct(c.mismatches, r.result.matched)}</span>
								<span class="cmpacts">
									{#if c.mismatches > 0}<button class="small" title="Opens a query for the keys where {c.name} differs, in the SQL workbench" onclick={() => compare?.ondrill(r.uid, { kind: 'column', column: c.name })}>Show differing rows</button>{/if}
									<button class="small ghost" title="Leave {c.name} out of the next compare, e.g. a load timestamp that differs on every build" onclick={ignore}>Ignore</button>
								</span>
							{/if}
						{:else}
							<span class="num cmpspan">{profileText(c, r.result.approxDistinct)}</span>
							<span class="cmpacts"><button class="small ghost" title="Leave {c.name} out of the next compare" onclick={ignore}>Ignore</button></span>
						{/if}
					</div>
				{:else if r.kind === 'cmpIgnored'}
					<div class="row cmpdetail cmpcols">
						<span class="mono ellipsis muted" title={r.column}>{r.column}</span>
						<span class="muted cmpspan">{r.now ? `ignored${r.pending ? ', applies on the next compare' : ''}` : 'compared again from the next compare'}</span>
						<span class="cmpacts"><button class="small ghost" onclick={() => compare?.onignore(r.uid, r.column, !r.now)}>{r.now ? 'Stop ignoring' : 'Ignore'}</button></span>
					</div>
				{:else if r.kind === 'cmpFoot'}
					<div class="row cmpdetail cmpfoot"><span class="muted ellipsis" title={footerText(r.stored, compare?.prodManifestAt ?? null, app.now)}>{footerText(r.stored, compare?.prodManifestAt ?? null, app.now)}</span></div>
				{:else if r.kind === 'unmapped'}
					<button class="row toggle" aria-expanded={r.open} onclick={() => (filesOpen = !filesOpen)}>
						<svg class="chev" class:open={r.open} width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2l3 3-3 3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
						<span class="muted">{r.count} changed {r.count === 1 ? "file dbt doesn't" : "files dbt doesn't"} count</span>
					</button>
				{:else if r.kind === 'file'}
					<div class="row file mono muted">
						<span class="letter git {r.status}">{r.status}</span>
						<button class="path mono ellipsis" class:sel={diffPath === r.path} title="Show the diff of {r.path}" onclick={() => onfile(r.path)}>{r.oldPath ? `${r.oldPath} → ${r.path}` : r.path}</button>
					</div>
				{:else if r.kind === 'group'}
					<button class="row toggle group" aria-expanded={r.open} onclick={() => ontoggle(r.group.depth)}>
						<svg class="chev" class:open={r.open} width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2l3 3-3 3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
						<span>{depthSummary(r.group)}</span>
						{#if r.group.failing}<StatusGlyph status="error" size={10} />{/if}
					</button>
				{:else}
					{@const n = r.node}
					<div class="row impact" use:nodeMenu={n}>
						<span class="name ellipsis">
							<TypeGlyph type={n.resourceType} live={app.liveStatus(n.uniqueId)} />
							<a href={nodeHref(pid, n.uniqueId)}>{n.name}</a>
						</span>
						<span class="muted ellipsis">{n.materialization ?? ''}</span>
						<span class="st"><StatusGlyph status={n.latestStatus ?? 'never'} /> <span class:muted={!n.latestStatus}>{statusText(n.latestStatus)}</span></span>
						{@render testsOf(n.tests)}
						<span class="muted ellipsis" title={n.via.join(', ')}>{n.via.join(', ')}</span>
						<span class="flags">
							{#if n.flags.includes('incremental')}<span class="chip" title="may need --full-refresh">incremental</span>{/if}
							{#if n.flags.includes('notBuilt')}<span class="chip" title="No successful build in local run history">not built yet</span>{/if}
						</span>
					</div>
				{/if}
			{/each}
		</div>
	</div>
</div>

<style>
	.scroll {
		flex: 1;
		min-height: 0;
		overflow: auto;
		transition: opacity 120ms;
	}
	.scroll.dim {
		opacity: 0.5;
	}
	.list {
		position: relative;
		min-width: 640px;
	}
	.row {
		display: grid;
		align-items: center;
		gap: 12px;
		height: 28px;
		padding: 0 16px;
		border-bottom: 1px solid var(--border-subtle);
		white-space: nowrap;
		min-width: 0;
	}
	.row > :global(*) {
		min-width: 0;
	}
	.head {
		grid-template-columns: 1fr;
		color: var(--muted);
		font-weight: 600;
		font-size: var(--fs-12);
		padding-top: 6px;
	}
	.changed { display: flex; padding-top: 0; }
	.root {
		grid-template-columns: 22px minmax(140px, 2fr) minmax(120px, 2fr) 110px 110px;
	}
	.root.cmp {
		grid-template-columns: 22px minmax(140px, 2fr) minmax(120px, 2fr) 110px 110px 220px;
	}
	.impact {
		grid-template-columns: minmax(140px, 2fr) 92px 100px 110px minmax(80px, 1.5fr) 240px;
	}
	.tests {
		gap: 5px;
	}
	.cmpcell {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	button.small {
		height: 22px;
		padding: 0 8px;
		font-size: var(--fs-12);
	}
	.cmpsum,
	.cmpdetail {
		grid-template-columns: minmax(0, 1fr);
		padding-left: 48px;
		font-size: var(--fs-12);
	}
	.cmpline {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.cmptoggle {
		display: inline-flex;
		align-items: center;
		gap: 14px;
		justify-self: start;
		max-width: 100%;
		height: 24px;
		padding: 0 6px;
		margin-left: -6px;
		border: none;
		background: none;
		text-align: left;
		overflow: hidden;
	}
	.cmptoggle:hover:not(.flat) {
		background: var(--raised);
	}
	.cmptoggle.flat {
		padding-left: 22px;
	}
	.stalechip {
		gap: 4px;
	}
	.cmpcols {
		grid-template-columns: minmax(120px, 240px) 130px 150px minmax(0, 1fr);
		padding-left: 64px;
	}
	.cmpacts,
	.cmpbtns {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.cmpacts {
		padding-left: 12px;
	}
	.cmpcols.head {
		color: var(--muted);
		font-weight: 600;
		padding-top: 0;
	}
	.cmpcols .num {
		text-align: right;
	}
	.cmpspan {
		grid-column: 2 / 4;
		text-align: left !important;
	}
	.cmpdetail:not(.cmpcols) {
		padding-left: 64px;
	}
	.name {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.gone {
		color: var(--muted);
		text-decoration: line-through;
	}
	.st {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.toggle {
		display: flex;
		width: 100%;
		border: none;
		border-bottom: 1px solid var(--border);
		border-radius: 0;
		background: none;
		text-align: left;
		gap: 6px;
	}
	.group {
		font-weight: 600;
	}
	.chev {
		flex: none;
		color: var(--muted);
		transition: transform 100ms;
	}
	.chev.open {
		transform: rotate(90deg);
	}
	.file {
		grid-template-columns: 22px 1fr;
		padding-left: 32px;
	}
	.letter {
		text-align: center;
	}
	.paths { display: flex; min-width: 0; gap: 8px; }
	.paths > :last-child:not(:first-child) { flex-shrink: 0; max-width: 50%; }
	.path {
		justify-self: start;
		max-width: 100%;
		border: none;
		border-radius: var(--radius);
		background: none;
		padding: 1px 6px;
		margin-left: -6px;
		color: var(--muted);
		text-align: left;
		cursor: pointer;
	}
	.path:hover {
		color: var(--text);
		text-decoration: underline;
	}
	.path.sel {
		background: var(--raised);
		color: var(--text);
	}
	.flags {
		display: flex;
		gap: 4px;
		overflow: hidden;
	}
</style>
