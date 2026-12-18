import { describe, it, expect } from 'vitest';
import { sqlDraft } from './sqlDraft';

const model = {
	uniqueId: 'model.demo.orders', name: 'orders', resourceType: 'model',
	relation: '"live"."Orders"', compiledCode: 'with a as (select 1)\nselect * from a'
};

describe('SQL runner drafts', () => {
	it('keeps compiled text distinct from querying the actual relation', () => {
		expect(sqlDraft(model, 'compiled')).toBe(model.compiledCode);
		expect(sqlDraft(model, 'relation')).toBe('select * from "live"."Orders"');
	});
	it('never substitutes source or relation text for missing compiled SQL', () => {
		expect(sqlDraft({ ...model, compiledCode: '  ' }, 'compiled')).toBeNull();
	});
	it('uses dbt resolution for an unbuilt source without a relation', () => {
		expect(sqlDraft({ ...model, uniqueId: 'source.demo.raw.orders', resourceType: 'source', relation: null }, 'relation'))
			.toBe("select * from {{ source('raw', 'orders') }}");
	});
});
