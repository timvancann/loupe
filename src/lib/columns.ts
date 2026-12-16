import type { TestInfo } from './api';

/** A node's column tests by lower-cased column name. Only tests attached to this node count: a
 * test on another model's column of the same name (relationships to this node) stays off. */
export function testsByColumn(nodeId: string, tests: TestInfo[]): Map<string, TestInfo[]> {
	const m = new Map<string, TestInfo[]>();
	for (const t of tests) {
		if (!t.column || t.attachedNode !== nodeId) continue;
		const k = t.column.toLowerCase();
		m.set(k, [...(m.get(k) ?? []), t]);
	}
	return m;
}
