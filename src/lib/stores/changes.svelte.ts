// The change set in memory, for the D8 badges, the palette and the project home line. It only
// listens: it never calls get_changes itself, so nothing starts dbt ls outside the Changes page
// (spec §2.6). The Changes page also reports what get_changes returned.

import { untrack } from 'svelte';
import { api, type ChangeBaseKind, type ChangeKind, type ChangesState } from '#lib/api.ts';
import { BASE_KINDS, buildableRoots } from '#lib/changes.ts';

class ChangesStore {
	/** by project id */
	states = $state.raw<Record<number, ChangesState>>({});
	#started = false;

	async start() {
		if (this.#started) return;
		this.#started = true;
		await api.onChangesUpdated((u) => this.update(u.projectId, u.state));
	}

	update(projectId: number, state: ChangesState) {
		// callers may run inside an effect: never subscribe it to the whole map
		this.states = { ...untrack(() => this.states), [projectId]: state };
	}

	#byId = new WeakMap<object, Map<string, ChangeKind>>();

	/** A node's D8 badge while a set is loaded, else null. */
	badge(projectId: number | null, uniqueId: string): { change: ChangeKind; base: ChangeBaseKind } | null {
		const set = projectId != null ? this.states[projectId]?.set : null;
		if (!set) return null;
		let m = this.#byId.get(set);
		if (!m) {
			m = new Map(set.roots.map((r) => [r.uniqueId, r.change]));
			this.#byId.set(set, m);
		}
		const change = m.get(uniqueId);
		return change ? { change, base: set.base.kind } : null;
	}

	/** "Branch: 3 changed, 40 downstream" for the project home, only while a set is in memory. */
	summary(projectId: number | null): { label: string; changed: number; downstream: number } | null {
		const set = projectId != null ? this.states[projectId]?.set : null;
		if (!set) return null;
		const label = BASE_KINDS.find((b) => b.kind === set.base.kind)?.label ?? set.base.kind;
		return { label, changed: buildableRoots(set.roots).length, downstream: set.impact.length };
	}

	/** Build impacted can start: the set is ready and not stale. */
	ready(projectId: number | null): boolean {
		const s = projectId != null ? this.states[projectId] : null;
		return !!s && s.state === 'ready' && !s.stale && !!s.set && buildableRoots(s.set.roots).length > 0;
	}
}

export const changes = new ChangesStore();
