import type { FreshnessHistory, FreshnessPoint, FreshnessSeries } from './api';

export interface SourceFreshnessView {
	/** the environments with a freshness series for this source, 'local' first */
	envs: string[];
	/** the one shown: the user's pick, else `prefer` (local when the header shows a local result,
	 * so the two agree), else the history's default (prod), else the first */
	env: string | null;
	series: FreshnessSeries | null;
	/** the newest check in that environment: its status, max_loaded_at and time belong together */
	point: FreshnessPoint | null;
}

/** One freshness result for a source page, so status, max_loaded_at and the limits the check
 * used all come from the same check. */
export function sourceFreshnessView(
	hist: FreshnessHistory | null,
	uniqueId: string,
	picked: string | null,
	prefer: string | null = null
): SourceFreshnessView {
	const mine = hist?.tables.filter((t) => t.uniqueId === uniqueId) ?? [];
	const envs = (hist?.sources ?? []).filter((s) => mine.some((t) => t.source === s));
	const env = [picked, prefer, hist?.defaultSource ?? null, envs[0] ?? null].find((e) => e != null && envs.includes(e)) ?? null;
	const series = mine.find((t) => t.source === env) ?? null;
	return { envs, env, series, point: series?.points.at(-1) ?? null };
}
