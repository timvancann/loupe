import { expect, it } from 'vitest';
import { impactOptions } from './columnImpact';
import { mockDefaultChangeSet } from './mock';

it('keeps declarations separate from a current production comparison and drops stale evidence', () => {
	const root = mockDefaultChangeSet().roots[0];
	const result = { columnsAdded: [], columnsRemoved: [{ name: 'id', dataType: 'int' }], columnsRetyped: [] };
	expect(impactOptions(root, null)).toHaveLength(2);
	expect(impactOptions(root, { stale: 'Edited', result })).toHaveLength(2);
	expect(impactOptions(root, { stale: null, result }).at(-1)).toMatchObject({ name: 'id', kind: 'removed', source: 'Prod compare' });
});
