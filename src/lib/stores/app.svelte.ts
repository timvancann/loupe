// App-wide state: current project, live runs per project, overlays. Live run state comes only from
// the backend's run-update events (subscribe first, then activeRun; see runState.ts).

import { api, type Project, type ProjectDetail, type RunSummary, type TreeItem } from '#lib/api.ts';
import type { Action, Verb } from '#lib/keys.ts';
import type { Crumb, TreeReveal } from '#lib/stores/crumbs.ts';
import { applySnapshot, applyUpdate, isShowing, type LiveState } from '#lib/runState.ts';
import { notifyRunFinished, setupNotifications } from '#lib/notify.ts';
import { runHref } from '#lib/paths.ts';
import { SqlSession } from '#lib/stores/sqlSession.svelte.ts';
import { goto } from '$app/navigation';

type SidebarPref = 'auto' | 'open' | 'closed';

class AppState {
	projects = $state<Project[]>([]);
	projectId = $state<number | null>(null);
	detail = $state<ProjectDetail | null>(null);
	tree = $state.raw<TreeItem[]>([]);
	/** live run state by project id; replaced whole on every change */
	live = $state.raw<Record<number, LiveState>>({});
	/** bumped when data may have changed (run finished, index updated): pages refetch */
	version = $state(0);
	/** Session-only preferences, independent of the target used to execute dbt. */
	historySource = $state<Record<number, string>>({});
	environmentRevision = $state(0);
	now = $state(Date.now());

	paletteOpen = $state(false);
	paletteQuery = $state('');
	drawerOpen = $state(false);
	switcherOpen = $state(false);
	sidebarPref = $state<SidebarPref>('auto');
	commandText = $state('');
	commandEl: HTMLInputElement | null = null;
	toast = $state<{ text: string; kind: 'error' | 'info' } | null>(null);
	/** most recent finished run per project, for "last run 2m ago" */
	lastFinished = $state.raw<Record<number, RunSummary>>({});
	/** breadcrumb after the project switcher, set by the page (see crumbs.ts) */
	crumbs = $state.raw<Crumb[]>([]);
	/** the sidebar shows only this folder, set by a folder crumb */
	treeScope = $state.raw<TreeReveal | null>(null);
	/** the `?` keyboard shortcuts sheet */
	shortcutsOpen = $state(false);
	/** the SQL page's draft, running query and result per project (sqlSession) */
	#sqlSessions = new Map<number, SqlSession>();
	/** a model-page run verb waiting for its scope key */
	pendingVerb = $state<Verb | null>(null);
	/** the page's own key handling (model and run pages), consulted by the global key handler */
	page: { model: boolean; codeTab: boolean; tabs?: boolean; handle: (a: Action) => void } | null = null;

	#started = false;
	#toastTimer: ReturnType<typeof setTimeout> | undefined;

	get liveRun(): LiveState | null {
		return this.projectId != null ? (this.live[this.projectId] ?? null) : null;
	}

	/** Live run of the current project while it runs or during the 10 s result hold. */
	get showingRun(): LiveState | null {
		const l = this.liveRun;
		return l && isShowing(l, this.now) ? l : null;
	}

	get targetName(): string {
		return this.detail?.target ?? this.detail?.defaultTarget ?? 'default';
	}

	get dbtReady(): boolean {
		return !!this.detail?.project.dbt.found && !this.detail.project.dbt.problem;
	}

	get runActive(): boolean {
		const l = this.liveRun;
		return !!l && !l.finished;
	}

	/** Live status of a node in the showing run, or null. */
	liveStatus(uniqueId: string): string | null {
		return this.showingRun?.nodes[uniqueId] ?? null;
	}

	async init() {
		if (this.#started) return;
		this.#started = true;
		setInterval(() => (this.now = Date.now()), 1000);
		await api.onRunUpdate((u) => {
			const prev = this.live[u.projectId] ?? null;
			const next = applyUpdate(prev, u);
			if (next === prev || !next) return;
			this.live = { ...this.live, [u.projectId]: next };
			if (u.finished) this.#onFinished(u.projectId, u.summary);
		});
		await api.onIndexUpdated((u) => {
			if (u.projectId === this.projectId) {
				this.refreshProject();
				this.version++;
			}
		});
		this.loadProjects();
		// a click on a run's notification opens the run (ruling 7)
		setupNotifications((pid, runId) => goto(runHref(pid, runId))).catch((e) => console.error('notifications', e));
		// the app menu mirrors the key bindings (ruling 8); it runs actions through actions.ts,
		// which imports this store, hence the dynamic import
		import('#lib/menu.ts').then((m) => m.installMenu()).catch((e) => console.error('menu', e));
	}

	async loadProjects() {
		try {
			this.projects = await api.listProjects();
			for (const p of this.projects) if (p.running) this.syncActive(p.id);
		} catch (e) {
			this.error(e);
		}
	}

	async syncActive(projectId: number) {
		const snap = await api.activeRun(projectId);
		const prev = this.live[projectId] ?? null;
		const next = applySnapshot(prev, snap);
		if (next !== prev && next) this.live = { ...this.live, [projectId]: next };
	}

	async openProject(id: number) {
		if (this.projectId === id && this.detail) return;
		this.projectId = id;
		this.detail = null;
		this.tree = [];
		await Promise.all([this.refreshProject(), this.syncActive(id)]);
	}

	async refreshProject() {
		const id = this.projectId;
		if (id == null) return;
		try {
			const [detail, tree] = await Promise.all([api.getProject(id), api.resourceTree(id)]);
			if (id !== this.projectId) return;
			this.detail = detail;
			this.tree = tree;
		} catch (e) {
			this.error(e);
		}
	}

	async run(command: string): Promise<number | null> {
		const id = this.projectId;
		const cmd = command.trim().replace(/^dbt\s+/, '');
		if (id == null || !cmd) return null;
		if (!this.dbtReady) {
			this.error(this.detail?.project.dbt.problem ?? 'Check the dbt environment on Overview.');
			return null;
		}
		try {
			return await api.runCommand(id, cmd);
		} catch (e) {
			this.error(e);
			return null;
		}
	}

	async refreshLineage() {
		if (this.projectId == null) return;
		try {
			await api.refreshLineage(this.projectId);
		} catch (e) {
			this.error(e);
		}
	}

	async cancel() {
		const l = this.liveRun;
		if (!l || l.finished) return;
		try {
			await api.cancelRun(l.runId);
		} catch (e) {
			this.error(e);
		}
	}

	get sidebarVisible(): boolean {
		return this.sidebarPref === 'open' || (this.sidebarPref === 'auto' && this.wide);
	}
	wide = $state(true);

	toggleSidebar() {
		this.sidebarPref = this.sidebarVisible ? 'closed' : 'open';
	}

	openPalette(query = '') {
		this.paletteQuery = query;
		this.paletteOpen = true;
	}

	error(e: unknown) {
		this.notify(typeof e === 'string' ? e : e instanceof Error ? e.message : String(e), 'error');
	}

	notify(text: string, kind: 'error' | 'info' = 'info') {
		this.toast = { text, kind };
		clearTimeout(this.#toastTimer);
		this.#toastTimer = setTimeout(() => (this.toast = null), kind === 'error' ? 8000 : 3000);
	}

	#onFinished(projectId: number, summary: RunSummary) {
		this.lastFinished = { ...this.lastFinished, [projectId]: summary };
		this.version++;
		if (projectId === this.projectId) this.refreshProject();
		this.loadProjects();
		if (typeof document !== 'undefined' && !document.hasFocus()) notifyRunFinished(summary);
	}

	/** The SQL page's state for a project; kept here so it survives navigation. */
	sqlSession(projectId: number): SqlSession {
		let s = this.#sqlSessions.get(projectId);
		if (!s) this.#sqlSessions.set(projectId, (s = new SqlSession(projectId)));
		return s;
	}

	/** The newest command of the current project, run again (the app menu's Rerun). */
	rerunLast() {
		const id = this.projectId;
		if (id == null) return;
		const cmd = this.lastFinished[id]?.command ?? this.projects.find((p) => p.id === id)?.latestRun?.command;
		if (cmd) this.run(cmd);
		else this.notify('No run to repeat yet');
	}
}

export const app = new AppState();
