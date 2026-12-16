import { expect, it } from 'vitest';
import { previewContext, previewMatches } from './preview';

const node = { relation: 'dev.orders', rawCode: 'select 1', compiledCode: 'select 1', compiledStale: false };

it('invalidates cached rows even when an edit leaves the previous compiled SQL in place', () => {
	const key = previewContext('orders', node, 'dev', null, 0, 0);
	for (const change of [{ rawCode: 'select 2' }, { compiledCode: 'select 2' }, { compiledStale: true }, { relation: null }]) {
		expect(previewContext('orders', { ...node, ...change }, 'dev', null, 0, 0)).not.toBe(key);
	}
	expect(previewContext('orders', node, 'dev', null, 0, 1)).not.toBe(key);
	expect(previewContext('orders', node, 'dev', null, 1, 0)).not.toBe(key);
	expect(previewContext('orders', node, 'prod', null, 0, 0)).not.toBe(key);
	expect(previewContext('orders', node, 'dev', '/state', 0, 0)).not.toBe(key);
});

it('rejects a response from a different execution context', () => {
	const result = { target: 'dev', deferPath: null, relation: node.relation };
	expect(previewMatches(result, node, 'dev', null)).toBe(true);
	expect(previewMatches(result, node, 'prod', null)).toBe(false);
	expect(previewMatches(result, node, 'dev', '/state')).toBe(false);
	expect(previewMatches({ ...result, relation: null }, node, 'dev', null)).toBe(false);
});
