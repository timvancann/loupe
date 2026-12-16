// Column completion for the SQL page: which tables a query reads through ref() and source(), and
// the columns to offer after `alias.` or `model_name.`. Pure; codemirror.ts wires it up.

import type { RefColumn, RefName } from './api';

export interface QueryTable {
	kind: 'ref' | 'source';
	/** As in RefName: the model name, or "source_name.table_name". */
	name: string;
	/** The alias after the call (`{{ ref('x') }} o`, `... as o`), if any. */
	alias: string | null;
}

/** Words that can follow a table without being its alias. */
const NOT_ALIAS = new Set(
	'where join inner left right full outer cross natural on using group order having limit union except intersect qualify window lateral as select from with and or'.split(' ')
);

const CALL = /\{\{-?\s*(ref|source)\s*\(([^)]*)\)\s*-?\}\}(?:\s+(?:as\s+)?([A-Za-z_]\w*))?/gi;

/** The ref() and source() tables in `sql`, in order. */
export function tablesIn(sql: string): QueryTable[] {
	const out: QueryTable[] = [];
	for (const m of sql.matchAll(CALL)) {
		const kind = m[1].toLowerCase() as 'ref' | 'source';
		const lits = [...m[2].matchAll(/['"]([^'"]+)['"]/g)].map((x) => x[1]);
		if (!lits.length || (kind === 'source' && lits.length < 2)) continue;
		// ref('package', 'model') names the model last; source('src', 'table')
		const name = kind === 'ref' ? lits[lits.length - 1] : `${lits[0]}.${lits[1]}`;
		const alias = m[3] && !NOT_ALIAS.has(m[3].toLowerCase()) ? m[3] : null;
		out.push({ kind, name, alias });
	}
	return out;
}

/** The table `qualifier` stands for: an alias, else an unaliased table's own name (the model
 * name, or a source's table name). */
export function tableFor(qualifier: string, sql: string): QueryTable | null {
	const q = qualifier.toLowerCase();
	const tables = tablesIn(sql);
	const short = (t: QueryTable) => (t.kind === 'source' ? t.name.split('.')[1] : t.name).toLowerCase();
	return tables.find((t) => t.alias?.toLowerCase() === q) ?? tables.find((t) => !t.alias && short(t) === q) ?? null;
}

/** The columns to offer after `qualifier.`, or null when it is no table of the query. */
export function columnsAfter(qualifier: string, sql: string, refs: RefName[]): { table: QueryTable; columns: RefColumn[] } | null {
	const table = tableFor(qualifier, sql);
	if (!table) return null;
	const r = refs.find((x) => x.kind === table.kind && x.name === table.name);
	return r ? { table, columns: r.columns } : null;
}

/** The "Open in SQL" seed for a node: `select * from {{ ref('x') }}`, or source() for a source
 * (whose source name only its unique id carries: source.<package>.<source>.<table>). */
export function selectAllFrom(node: { resourceType: string; name: string; uniqueId: string }): string {
	if (node.resourceType === 'source') {
		const src = node.uniqueId.split('.')[2] ?? '';
		const table = node.name.startsWith(`${src}.`) ? node.name.slice(src.length + 1) : node.name;
		return `select * from {{ source('${src}', '${table}') }}`;
	}
	return `select * from {{ ref('${node.name}') }}`;
}

/** Every column of the tables the query reads, for completing a bare word. */
export function queryColumns(sql: string, refs: RefName[]): { column: string; dataType: string | null; table: string }[] {
	const out: { column: string; dataType: string | null; table: string }[] = [];
	const seen = new Set<string>();
	for (const t of tablesIn(sql)) {
		const r = refs.find((x) => x.kind === t.kind && x.name === t.name);
		for (const c of r?.columns ?? []) {
			if (seen.has(c.name)) continue;
			seen.add(c.name);
			out.push({ column: c.name, dataType: c.dataType, table: t.alias ?? t.name });
		}
	}
	return out;
}

/** Whether the cursor (end of `before`) is where a column goes: right after select, where,
 * on, by, and, or, having, a comma or an opening parenthesis. */
export function atColumnSlot(before: string): boolean {
	return /(?:\b(?:select|distinct|where|on|by|and|or|having|when|then|else)|[,(=<>])\s*$/i.test(before);
}
