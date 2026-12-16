import type { NodeDetail, QueryResult } from './api';

type PreviewNode = Pick<NodeDetail, 'relation' | 'rawCode' | 'compiledCode' | 'compiledStale'>;

/** Session only. Track environment changes by revision so no variable values enter the cache. */
export function previewContext(key: string, node: PreviewNode, target: string | null, deferPath: string | null,
	indexRevision: number, environmentRevision: number) {
	return JSON.stringify([
		key, target, deferPath, node.relation, node.rawCode, node.compiledCode,
		node.compiledStale, indexRevision, environmentRevision
	]);
}

export function previewMatches(result: Pick<QueryResult, 'target' | 'deferPath' | 'relation'>,
	node: PreviewNode, target: string | null, deferPath: string | null) {
	return result.target === target && result.deferPath === deferPath && result.relation === node.relation;
}
