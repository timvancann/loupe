import type { NodeDetail } from './api';
import { selectAllFrom } from './sqlComplete';

export type DraftKind = 'compiled' | 'relation';
type Asset = Pick<NodeDetail, 'uniqueId' | 'name' | 'resourceType' | 'relation' | 'compiledCode'>;

export function sqlDraft(node: Asset, kind: DraftKind): string | null {
	if (kind === 'compiled') return node.compiledCode?.trim() ? node.compiledCode : null;
	return node.relation?.trim() ? `select * from ${node.relation}` : selectAllFrom(node);
}
