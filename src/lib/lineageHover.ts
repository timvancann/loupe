// What stays lit while the pointer is over a lineage node or edge; everything else fades.
// Works on the edges as displayed ([parent, child], via edges and "+N more" stand-ins included).

import { edgeKey } from './lineage.ts';

export interface Lit {
	nodes: Set<string>;
	/** edgeKey(parent, child) */
	edges: Set<string>;
}

function reach(start: string, next: Map<string, string[]>): Set<string> {
	const seen = new Set([start]);
	const todo = [start];
	while (todo.length) {
		for (const n of next.get(todo.pop()!) ?? []) {
			if (!seen.has(n)) {
				seen.add(n);
				todo.push(n);
			}
		}
	}
	return seen;
}

/** A node with its full displayed ancestry and descendancy, and the edges along those chains. */
export function litByNode(id: string, edges: [string, string][]): Lit {
	const up = new Map<string, string[]>();
	const down = new Map<string, string[]>();
	for (const [p, c] of edges) {
		(up.get(c) ?? up.set(c, []).get(c)!).push(p);
		(down.get(p) ?? down.set(p, []).get(p)!).push(c);
	}
	const anc = reach(id, up);
	const desc = reach(id, down);
	const lit: Lit = { nodes: new Set([...anc, ...desc]), edges: new Set() };
	for (const [p, c] of edges) {
		if ((anc.has(p) && anc.has(c)) || (desc.has(p) && desc.has(c))) lit.edges.add(edgeKey(p, c));
	}
	return lit;
}

/** An edge and its two endpoints. */
export function litByEdge(parent: string, child: string): Lit {
	return { nodes: new Set([parent, child]), edges: new Set([edgeKey(parent, child)]) };
}
