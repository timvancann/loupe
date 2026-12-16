// The last pages visited in a project, newest first, for the search palette's empty query
// (ruling 9). Kept per project in localStorage.

export interface RecentPage {
	/** pathname, without the query: a page counts once whatever tab it was on */
	href: string;
	label: string;
	/** the crumbs above it, e.g. "models / marts" */
	trail: string;
}

export const RECENT_MAX = 8;
const key = (pid: number) => `loupe.recent.${pid}`;

/** The page put first, any earlier visit of it dropped, at most `max` kept. */
export function pushRecent(list: RecentPage[], page: RecentPage, max = RECENT_MAX): RecentPage[] {
	return [page, ...list.filter((p) => p.href !== page.href)].slice(0, max);
}

export function loadRecent(pid: number): RecentPage[] {
	try {
		const v = JSON.parse(localStorage.getItem(key(pid)) ?? '[]');
		return Array.isArray(v) ? v.filter((p) => typeof p?.href === 'string' && typeof p?.label === 'string') : [];
	} catch {
		return [];
	}
}

export function rememberPage(pid: number, page: RecentPage) {
	try {
		const list = loadRecent(pid);
		if (list[0]?.href === page.href && list[0].label === page.label && list[0].trail === page.trail) return;
		localStorage.setItem(key(pid), JSON.stringify(pushRecent(list, page)));
	} catch {
		/* storage unavailable */
	}
}

/** Drops a project's recent pages: its id can be reused by a project linked later. */
export function forgetRecent(pid: number) {
	try {
		localStorage.removeItem(key(pid));
	} catch {
		/* storage unavailable */
	}
}
