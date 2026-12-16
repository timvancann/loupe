// URL builders. Unique ids contain dots and may contain anything else: always encoded.

export const homeHref = (pid: number) => `/project/${pid}`;
export const runsHref = (pid: number) => `/project/${pid}/runs`;
export const runHref = (pid: number, runId: number) => `/project/${pid}/runs/${runId}`;

/** Insights (ruling 12): per-node trends over 14 days; no source picks prod when there is one. */
export const insightsHref = (pid: number, source?: string) => `/project/${pid}/runs/insights${source ? `?${new URLSearchParams({ source })}` : ''}`;

export const RUN_TABS = ['timeline', 'results', 'log', 'compare'] as const;
export type RunTab = (typeof RUN_TABS)[number];
export interface RunView {
	tab: RunTab | null;
	node: string | null;
}

/** The run page with a tab and a node in its query (ruling 4); null parts are left out. */
export function runViewHref(pid: number, runId: number, view: RunView): string {
	const q = new URLSearchParams();
	if (view.tab) q.set('tab', view.tab);
	if (view.node) q.set('node', view.node);
	const qs = q.toString();
	return `${runHref(pid, runId)}${qs ? `?${qs}` : ''}`;
}

/** One node's result in a run: every mention of a failure links here. */
export const runResultHref = (pid: number, runId: number, uniqueId?: string | null) =>
	runViewHref(pid, runId, { tab: 'results', node: uniqueId ?? null });

/** Reads the run page's query; unknown tabs read as none. */
export function parseRunView(q: Pick<URLSearchParams, 'get'>): RunView {
	const tab = q.get('tab');
	return {
		tab: (RUN_TABS as readonly string[]).includes(tab ?? '') ? (tab as RunTab) : null,
		node: q.get('node') || null
	};
}

/** `seed` opens the SQL page with that query in the editor; `from` names where it came from. */
export const sqlHref = (pid: number, seed?: string, from?: string) =>
	`/project/${pid}/sql${seed ? `?${new URLSearchParams(from ? { sql: seed, from } : { sql: seed })}` : ''}`;
export const changesHref = (pid: number) => `/project/${pid}/changes`;
/** The selector Lineage page (ruling 16); `select` is a dbt selector. */
export const lineageHref = (pid: number, select?: string) =>
	`/project/${pid}/lineage${select ? `?${new URLSearchParams({ select })}` : ''}`;
/** `section` jumps to that check's section (its element id) on the Health page. */
export const healthHref = (pid: number, section?: 'connection' | 'freshness' | 'drift' | 'diagnostics') =>
	`/project/${pid}/health${section ? `#${section}` : ''}`;

export const TABS = ['overview', 'lineage', 'code', 'columns', 'data'] as const;
export type Tab = (typeof TABS)[number];

/** The tabs that make sense for a resource: exposures have no code, columns or data; seeds
 * and sources have no SQL; analyses are never materialized. */
export function tabsFor(node: { resourceType: string; rawCode: string | null }): Tab[] {
	switch (node.resourceType) {
		case 'model':
		case 'snapshot':
			return node.rawCode ? [...TABS] : ['overview', 'lineage', 'columns', 'data'];
		case 'seed':
		case 'source':
			return ['overview', 'lineage', 'columns', 'data'];
		case 'analysis':
			return ['overview', 'lineage', 'code'];
		default:
			return ['overview', 'lineage'];
	}
}

export function nodeHref(pid: number, uniqueId: string, tab?: Tab, column?: string): string {
	const q = new URLSearchParams();
	if (tab && tab !== 'overview') q.set('tab', tab);
	if (column) q.set('column', column);
	const qs = q.toString();
	return `/project/${pid}/node/${encodeURIComponent(uniqueId)}${qs ? `?${qs}` : ''}`;
}

/** A test, shown where its result lives: the Tests section of the node it checks, that test
 * opened and marked. The node page sends `/node/<test id>` here too. */
export const testHref = (pid: number, nodeUid: string, testUid: string) =>
	`${nodeHref(pid, nodeUid)}?${new URLSearchParams({ test: testUid })}`;

export const macroHref = (pid: number, uniqueId: string) => `/project/${pid}/macro/${encodeURIComponent(uniqueId)}`;

export const LAST_PAGE_KEY = 'loupe.lastPage';
