// App-wide state: current project, live runs per project, overlays. Live run state comes only from
// the backend's run-update events (subscribe first, then activeRun; see runState.ts).

import { api, type BuildStatus, type BuildWhich, type Project, type ProjectDetail, type RunSummary, type TreeItem } from '#lib/api.ts';
import type { Action, Verb } from '#lib/keys.ts';
import type { Crumb, TreeReveal } from '#lib/stores/crumbs.ts';
import { RunQueue, activeChangeBuild, isShowing, type LiveState } from '#lib/runState.ts';
import { commandVerb } from '#lib/status.ts';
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
	builds = $state.raw<Record<string, BuildStatus>>({});
	comparing = $state.raw<{uniqueId: string; name: string} | null>(null);
	#refresh = 0;
	/** live run state by project id; replaced whole on every change */
	#queues = new Map<number, RunQueue>();
	active = $state.raw<Record<number, Record<number, LiveState>>>({});
	live = $state.raw<Record<number, LiveState | null>>({});
	starting = $state<Record<number, BuildWhich | undefined>>({});
	cancelling = $state<Record<number, boolean>>({});

	#queue(pid: number) {
		let queue = this.#queues.get(pid);
		if (!queue) this.#queues.set(pid, queue = new RunQueue());
		return queue;
	}

	#publish(pid: number, queue: RunQueue) {
		this.active = { ...this.active, [pid]: { ...queue.active } };
		this.live = { ...this.live, [pid]: queue.showing };
	}

	changeBuild(pid: number) {
		return activeChangeBuild(this.active[pid] ?? {});
	}

	async buildChanges(pid: number, which: BuildWhich, defer?: boolean) {
		if (this.starting[pid] || this.changeBuild(pid)) return;
		this.starting[pid] = which;
		try {
			const id = await api.buildChanges(pid, which, defer);
			const queue = this.#queue(pid);
			if (!queue.active[id] && !queue.hasFinished(id)) await this.syncActive(pid);
			if (!queue.hasFinished(id)) {
				const run = queue.active[id]?.summary;
				this.notify(`Build #${id} ${run?.status ?? 'queued'} on ${run?.target ?? this.targetName}`, 'info', runHref(pid, id));
			}
		} catch (e) {
			this.error(e);
		} finally {
			delete this.starting[pid];
		}
	}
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
	toast = $state<{ text: string; kind: 'error' | 'info' | 'success'; href?: string } | null>(null);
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
			const queue = this.#queue(u.projectId);
			if (!queue.update(u)) return;
			this.#publish(u.projectId, queue);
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
		if (!snap) return;
		const queue = this.#queue(projectId);
		queue.restore(snap, await api.listRuns(projectId).catch(() => []));
		this.#publish(projectId, queue);
	}

	async openProject(id: number) {
		if (this.projectId === id && this.detail) return;
		this.projectId = id;
		this.detail = null;
		this.tree = [];
		this.builds = {};
		this.comparing = null;
		await Promise.all([this.refreshProject(), this.syncActive(id)]);
	}

	async refreshProject() {
		const request = ++this.#refresh;
		const id = this.projectId;
		if (id == null) return;
		try {
			const [detail, tree] = await Promise.all([api.getProject(id), api.resourceTree(id)]);
			if (id !== this.projectId || request !== this.#refresh) return;
			if (this.detail?.target !== detail.target) {
				this.builds = {};
				this.comparing = null;
			}
			this.detail = detail;
			this.tree = tree;
			void api.buildStatus(id).catch(() => ({})).then(builds => {
				if (id === this.projectId && request === this.#refresh) this.builds = builds;
			});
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
		await this.cancelRun(l.summary);
	}

	async cancelRun(run: RunSummary) {
		const queue = this.#queue(run.projectId);
		if (this.cancelling[run.id] || queue.hasFinished(run.id) || run.source !== 'local' || !['queued', 'running'].includes(run.status)) return;
		this.cancelling[run.id] = true;
		this.notify(`Cancelling run #${run.id}…`);
		try {
			await api.cancelRun(run.id);
		} catch (e) {
			delete this.cancelling[run.id];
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

	notify(text: string, kind: 'error' | 'info' | 'success' = 'info', href?: string) {
		this.toast = { text, kind, href };
		clearTimeout(this.#toastTimer);
		this.#toastTimer = setTimeout(() => (this.toast = null), kind === 'error' ? 8000 : href ? 5000 : 3000);
	}

	#onFinished(projectId: number, summary: RunSummary) {
		this.lastFinished = { ...this.lastFinished, [projectId]: summary };
		this.version++;
		if (projectId === this.projectId) this.refreshProject();
		this.loadProjects();
		delete this.cancelling[summary.id];
		if (typeof document !== 'undefined' && !document.hasFocus()) {
			notifyRunFinished(summary);
		} else {
			const outcome = summary.status === 'success' ? 'succeeded' : summary.status === 'error' ? 'failed' : 'cancelled';
			const label = `dbt ${commandVerb(summary.command)} ${outcome}`;
			const target = summary.target ? ` on ${summary.target}` : '';
			const kind = summary.status === 'error' ? 'error' : summary.status === 'success' ? 'success' : 'info';
			this.notify(`#${summary.id} · ${label}${target}`, kind, runHref(projectId, summary.id));
		}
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
