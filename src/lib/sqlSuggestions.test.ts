import { describe, expect, it } from 'vitest';
import { CompletionContext } from '@codemirror/autocomplete';
import { EditorState } from '@codemirror/state';
import { sql } from '@codemirror/lang-sql';
import type { RefName } from './api';
import { dialectFor, sqlSuggestions } from './sqlSuggestions';

const refs: RefName[] = [
	{ kind: 'ref', name: 'orders', columns: [{ name: 'status', dataType: 'VARCHAR' }] },
	{ kind: 'source', name: 'raw.payments', columns: [{ name: 'amount', dataType: 'NUMBER' }] }
];
function complete(doc: string, adapter = 'snowflake') {
	const state = EditorState.create({ doc, extensions: [sql({ dialect: dialectFor(adapter) })] });
	return sqlSuggestions(() => refs, adapter)(new CompletionContext(state, doc.length, false))?.options ?? [];
}
const labels = (doc: string, adapter?: string) => complete(doc, adapter).map(o => o.label);
const query = "select * from {{ ref('orders') }} where ";

describe('SQL suggestions', () => {
	it('offers predicates instead of project names after an expression', () => {
		expect(labels(query + 'status is')).toEqual(['is null', 'is not null']);
		expect(labels(query + 'status is ')).toContain('not null');
		expect(labels(query + 'status IS NOT ')).toEqual(['NULL']);
		expect(labels(query + 'status is null ')).not.toContain('orders');
	});
	it('confines refs to table positions and dbt calls', () => {
		expect(complete('select * from ord')[0].apply).toBe("{{ ref('orders') }}");
		expect(labels("select * from {{ source('ra")).toEqual(['raw.payments']);
		expect(labels("select * from {{ source('raw', 'pa")).toEqual(['payments']);
		expect(labels('with recent as (select 1) select * from rec')).toContain('recent');
		expect(labels(query + 'st')).toContain('status');
		expect(labels(query + 'st')).not.toContain('orders');
	});
	it('uses target functions and clauses', () => {
		expect(labels('select iff')).toContain('iff');
		expect(labels('select iff', 'duckdb')).not.toContain('iff');
		expect(labels('select strf', 'duckdb')).toContain('strftime');
		expect(labels('select * from t qua', 'postgres')).not.toContain('qualify');
	});
	it('ignores comments and strings and isolates statements', () => {
		for (const tail of ["status = 'ord", '-- ord', '/* ord', '-- x.', "-- {{ ref('o"]) expect(labels(query + tail)).toEqual([]);
		expect(labels("select 1 /* from orders */ where ")).not.toContain('status');
		expect(labels(query + "true; select * from {{ source('raw','payments') }} where ")).not.toContain('status');
	});
	it('resolves aliases for compiled tables and dbt calls', () => {
		expect(labels('select * from "db"."dev"."orders" o where o.')).toEqual(['status']);
		expect(labels("select * from {{ source('raw','payments') }} p where p.")).toEqual(['amount']);
	});
});
