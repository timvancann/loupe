import type { ChangeNode, ColumnChange, DiffResult } from './api';

type Evidence = {
	stale: string | null;
	result: Pick<DiffResult, 'columnsAdded' | 'columnsRemoved' | 'columnsRetyped'>;
};

/** Keep evidence separate even when a warehouse column and declaration share a name. */
export function impactOptions(root: ChangeNode, comparison?: Evidence | null) {
	const entries: (ColumnChange & { source: string })[] = root.columnChanges.map((c) => ({ ...c, source: 'Manifest' }));
	if (comparison && !comparison.stale) {
		const source = 'Prod compare';
		const { columnsAdded, columnsRemoved, columnsRetyped } = comparison.result;
		for (const { name, dataType } of columnsRemoved) entries.push({ source, name, kind: 'removed', before: dataType, after: null });
		for (const { name, devType, prodType } of columnsRetyped) entries.push({ source, name, kind: 'retyped', before: prodType, after: devType });
		for (const { name, dataType } of columnsAdded) entries.push({ source, name, kind: 'added', before: null, after: dataType });
	}
	return entries;
}
