import { goto } from '$app/navigation';
import type { NodeDetail } from './api';
import { app } from './stores/app.svelte';
import { sqlHref } from './paths';
import { sqlDraft, type DraftKind } from './sqlDraft';

export function openSql(pid: number, node: NodeDetail, kind: DraftKind, limit?: number) {
	if (app.projectId !== pid) return;
	const sql = sqlDraft(node, kind);
	if (!sql) {
		app.notify(`No compiled SQL for ${node.name}. Compile it first.`, 'error');
		return;
	}
	const session = app.sqlSession(pid);
	if (limit != null) session.limit = limit;
	// Compiled models can be large and contain literals. Keep them out of URL history.
	session.pendingDraft = { sql, from: node.name };
	if (kind === 'compiled' && node.compiledStale) app.notify('Compiled SQL is stale. The source has changed.');
	void goto(sqlHref(pid));
}
