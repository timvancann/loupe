import { describe, expect, it } from 'vitest';
import type { TestInfo } from './api';
import { testsByColumn } from './columns';

const test = (uniqueId: string, column: string | null, attachedNode: string | null): TestInfo => ({
	uniqueId,
	name: uniqueId,
	kind: 'data',
	column,
	status: null,
	meta: {},
	message: null,
	failures: null,
	lastRunId: null,
	compiledSql: null,
	compiledSqlMissing: null,
	failingRowsSql: null,
	testName: null,
	attachedNode
});

describe('testsByColumn', () => {
	it("puts a test on a column only when it is attached to this node", () => {
		const m = testsByColumn('model.p.dim', [
			test('own', 'Customer_ID', 'model.p.dim'),
			// relationships from fct.customer_id to dim: listed with dim's tests, not on its column
			test('other', 'customer_id', 'model.p.fct'),
			// ambiguous attachment: no column
			test('unknown', 'customer_id', null),
			test('model-level', null, 'model.p.dim')
		]);
		expect([...m.keys()]).toEqual(['customer_id']);
		expect(m.get('customer_id')!.map((t) => t.uniqueId)).toEqual(['own']);
	});
});
