import { describe, expect, it } from 'vitest';
import { litByEdge, litByNode } from './lineageHover';
import { edgeKey } from './lineage';
import { nodeSelector, scopedCommand, selector } from './keys';

describe('lineage hover', () => {
	// a -> b -> c -> d, x -> c, b -> y (a sibling branch of c's ancestry), z unrelated
	const edges: [string, string][] = [
		['a', 'b'],
		['b', 'c'],
		['c', 'd'],
		['x', 'c'],
		['b', 'y'],
		['z', 'y']
	];

	it('lights a node with its full ancestry and descendancy', () => {
		const lit = litByNode('c', edges);
		expect([...lit.nodes].sort()).toEqual(['a', 'b', 'c', 'd', 'x']);
		expect([...lit.edges].sort()).toEqual([edgeKey('a', 'b'), edgeKey('b', 'c'), edgeKey('c', 'd'), edgeKey('x', 'c')].sort());
	});

	it('leaves out siblings: an ancestor\'s other children are not on the chain', () => {
		const lit = litByNode('c', edges);
		expect(lit.nodes.has('y')).toBe(false);
		expect(lit.edges.has(edgeKey('b', 'y'))).toBe(false);
	});

	it('handles a node without edges and cycles', () => {
		expect([...litByNode('q', edges).nodes]).toEqual(['q']);
		const cyc = litByNode('a', [['a', 'b'], ['b', 'a']]);
		expect([...cyc.nodes].sort()).toEqual(['a', 'b']);
	});

	it('lights an edge with its two endpoints only', () => {
		const lit = litByEdge('b', 'c');
		expect([...lit.nodes]).toEqual(['b', 'c']);
		expect([...lit.edges]).toEqual([edgeKey('b', 'c')]);
	});
});

describe('scopes', () => {
	it('selects both directions with +name+', () => {
		expect(selector('orders', 'both')).toBe('+orders+');
		expect(scopedCommand('test', 'orders', 'both')).toBe('test -s +orders+');
	});

	it('prefixes sources', () => {
		expect(nodeSelector('source', 'raw.orders')).toBe('source:raw.orders');
		expect(nodeSelector('model', 'orders')).toBe('orders');
	});
});
