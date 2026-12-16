import { describe, expect, it } from 'vitest';
import type { RefName } from './api';
import { atColumnSlot, columnsAfter, queryColumns, selectAllFrom, tablesIn } from './sqlComplete';

const cols = (...names: string[]) => names.map((name) => ({ name, dataType: name === 'amount' ? 'NUMBER' : null }));
const names = (r: { columns: { name: string }[] } | null) => r?.columns.map((c) => c.name);

const refs: RefName[] = [
	{ kind: 'ref', name: 'stg_orders', columns: cols('order_id', 'customer_id', 'status') },
	{ kind: 'ref', name: 'stg_customers', columns: cols('customer_id', 'first_name') },
	{ kind: 'source', name: 'raw.payments', columns: cols('id', 'amount') }
];

const sql = `select o.order_id
from {{ ref('stg_orders') }} o
join {{ ref("stg_customers") }} as c using (customer_id)
left join {{ source('raw', 'payments') }} on true
where o.`;

describe('tablesIn', () => {
	it('finds ref and source calls with their aliases, not keywords', () => {
		expect(tablesIn(sql)).toEqual([
			{ kind: 'ref', name: 'stg_orders', alias: 'o' },
			{ kind: 'ref', name: 'stg_customers', alias: 'c' },
			{ kind: 'source', name: 'raw.payments', alias: null }
		]);
		expect(tablesIn("from {{ ref('pkg', 'stg_orders') }}\nwhere 1")).toEqual([{ kind: 'ref', name: 'stg_orders', alias: null }]);
	});
});

describe('columnsAfter', () => {
	it('offers the columns of the aliased table', () => {
		expect(names(columnsAfter('o', sql, refs))).toEqual(['order_id', 'customer_id', 'status']);
		expect(names(columnsAfter('C', sql, refs))).toEqual(['customer_id', 'first_name']);
	});
	it('takes an unaliased table by its own name, a source by its table name', () => {
		expect(names(columnsAfter('payments', sql, refs))).toEqual(['id', 'amount']);
		expect(names(columnsAfter('stg_orders', "select * from {{ ref('stg_orders') }} where stg_orders.", refs))).toContain('status');
	});
	it('is null for anything else', () => {
		expect(columnsAfter('x', sql, refs)).toBeNull();
		expect(columnsAfter('stg_orders', sql, refs)).toBeNull(); // aliased as o
		expect(columnsAfter('t', "from {{ ref('unknown') }} t", refs)).toBeNull();
	});
});

describe('selectAllFrom', () => {
	it('seeds ref() for models and source() for sources', () => {
		expect(selectAllFrom({ resourceType: 'model', name: 'fct_orders', uniqueId: 'model.jaffle.fct_orders' })).toBe("select * from {{ ref('fct_orders') }}");
		expect(selectAllFrom({ resourceType: 'source', name: 'orders', uniqueId: 'source.jaffle.raw.orders' })).toBe("select * from {{ source('raw', 'orders') }}");
	});
});

describe('queryColumns', () => {
	it('lists each column of the tables read once, with the table it comes from', () => {
		const cols = queryColumns(sql, refs);
		expect(cols.map((c) => c.column)).toEqual(['order_id', 'customer_id', 'status', 'first_name', 'id', 'amount']);
		expect(cols.find((c) => c.column === 'amount')).toMatchObject({ table: 'raw.payments', dataType: 'NUMBER' });
	});
	it('works for a query without aliases', () => {
		const q = "select * from {{ ref('stg_orders') }} where ";
		expect(queryColumns(q, refs).map((c) => c.column)).toEqual(['order_id', 'customer_id', 'status']);
	});
});

describe('atColumnSlot', () => {
	it('is true where a column goes', () => {
		for (const s of ['select ', "from {{ ref('x') }} where ", 'where a = 1 and ', 'group by ', 'select a, ', 'coalesce(', 'on o.id = ']) {
			expect(atColumnSlot(s), s).toBe(true);
		}
	});
	it('is false after from, a table or a column', () => {
		for (const s of ['select * from ', "from {{ ref('x') }} ", 'select a ', 'join ']) {
			expect(atColumnSlot(s), s).toBe(false);
		}
	});
});
