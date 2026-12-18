import type { Completion, CompletionContext, CompletionResult } from '@codemirror/autocomplete';
import { syntaxTree } from '@codemirror/language';
import { MSSQL, MySQL, PostgreSQL, SQLite, StandardSQL, SQLDialect } from '@codemirror/lang-sql';
import type { RefName } from './api';
import { atColumnSlot, columnsAfter, queryColumns } from './sqlComplete';

const duckdb = SQLDialect.define({ doubleDollarQuotedStrings: true });
const snowflake = SQLDialect.define({ slashComments: true, doubleDollarQuotedStrings: true });
const bigquery = SQLDialect.define({ identifierQuotes: '`', hashComments: true, doubleQuotedStrings: true });
const dialects: Record<string, SQLDialect> = {
	postgres: PostgreSQL, postgresql: PostgreSQL, redshift: PostgreSQL, mysql: MySQL,
	sqlserver: MSSQL, fabric: MSSQL, sqlite: SQLite, snowflake, duckdb, bigquery
};
export const dialectFor = (adapter: string) => dialects[adapter] ?? StandardSQL;

const functions: Record<string, string> = {
	snowflake: 'iff ifnull nvl try_to_number try_to_date to_timestamp_ntz parse_json get_path dateadd datediff count_if listagg',
	duckdb: 'strftime strptime try_strptime date_diff list list_transform struct_pack regexp_matches count_if',
	bigquery: 'safe_cast safe_divide ifnull countif array_agg format_timestamp timestamp_diff date_diff',
	postgres: 'string_agg jsonb_build_object generate_series to_char date_part',
	redshift: 'dateadd datediff listagg nvl',
	sqlserver: 'isnull dateadd datediff convert try_convert getdate',
	mysql: 'ifnull date_format group_concat'
};

function tableOption(r: RefName): Completion {
	const [source, ...table] = r.name.split('.');
	return {
		label: r.name, detail: r.kind, type: r.kind === 'ref' ? 'class' : 'namespace',
		apply: r.kind === 'ref' ? `{{ ref('${r.name}') }}` : `{{ source('${source}', '${table.join('.')}') }}`
	};
}

// The project index is keyed by dbt names. Resolve physical names only when the
// last component identifies one asset, so compiled drafts also get column hints.
function withRelations(statement: string, refs: RefName[]) {
	return statement.replace(/\b(from|join)\s+((?:["`]?\w+["`]?\.)*["`]?\w+["`]?)/gi, (whole, verb, path: string) => {
		const name = path.replace(/["`]/g, '').split('.').at(-1)?.toLowerCase();
		const matches = refs.filter(r => r.name.split('.').at(-1)?.toLowerCase() === name);
		return matches.length === 1 ? `${verb} ${tableOption(matches[0]).apply}` : whole;
	});
}

export function sqlSuggestions(refs: () => RefName[], adapter: string) {
	const qualify = ['snowflake', 'duckdb', 'bigquery', 'redshift', 'databricks'].includes(adapter);
	const clauses = ['from', 'where', 'join', 'left join', 'inner join', 'on', 'group by', 'having', 'order by', 'limit', 'union all', 'as', 'and', 'or', 'over', 'partition by'];
	if (qualify) clauses.push('qualify');
	const builtins = ('count sum avg min max coalesce nullif cast lower upper trim concat substring round abs row_number rank dense_rank lag lead current_date current_timestamp ' + (functions[adapter] ?? '')).trim().split(' ');

	return (ctx: CompletionContext): CompletionResult | null => {
		const tree = syntaxTree(ctx.state);
		const token = tree.resolveInner(ctx.pos, -1);
		if (/Comment/.test(token.name)) return null;
		const sourceTable = ctx.matchBefore(/\bsource\(\s*['"][\w-]+['"]\s*,\s*['"][\w-]*$/i);
		if (sourceTable) {
			const [, source, , prefix] = sourceTable.text.split(/['"]/);
			const options = refs().filter(r => r.kind === 'source' && r.name.startsWith(source + '.'))
				.map(r => ({ label: r.name.slice(source.length + 1), type: 'namespace' }));
			return { from: ctx.pos - prefix.length, options, validFor: /^[\w-]*$/ };
		}
		const call = ctx.matchBefore(/\b(ref|source)\(\s*['"][\w.]*$/i);
		if (call) {
			const kind = /^ref/i.test(call.text) ? 'ref' : 'source';
			const quote = call.text[call.text.search(/['"]/)];
			const from = call.from + call.text.indexOf(quote) + 1;
			const options = refs().filter(r => r.kind === kind).map(r => ({
				...tableOption(r), apply: kind === 'source' ? r.name.split('.').join(`${quote}, ${quote}`) : r.name
			}));
			return { from, options, validFor: /^[\w.]*$/ };
		}
		if (token.name === 'String' || token.name === 'QuotedIdentifier') return null;
		const word = ctx.matchBefore(/\w*$/);
		if (!word) return null;
		const { from, text } = word;
		// Whitespace between statements belongs to Script. Use the preceding
		// statement only if its terminating semicolon hasn't been crossed.
		let statement = token.name === 'Script' ? tree.topNode.childBefore(ctx.pos) : token;
		while (statement && statement.name !== 'Statement') statement = statement.parent;
		const ended = statement?.lastChild?.name === ';' && statement.to <= from;
		const start = statement ? (ended ? statement.to : statement.from) : 0;
		const before = ctx.state.sliceDoc(start, from);
		const upper = /^[A-Z]/.test(text || before.trim().split(/\s+/).at(-1) || '');
		const words = (labels: string[], type = 'keyword'): Completion[] => labels
			.filter(label => label.startsWith(text.toLowerCase()))
			.map(label => ({ label: upper ? label.toUpperCase() : label, type, boost: label === 'is null' || label === 'null' ? 2 : 0 }));
		const result = (options: Completion[]): CompletionResult | null => options.length ? { from, options } : null;
		if (/\bis\s+not\s+$/i.test(before)) return result(words(['null']));
		if (/\bis\s+$/i.test(before)) return result(words(['null', 'not null']));
		if (!before.trim() || /;\s*$/.test(before)) return result(words(['select', 'with']));
		const tableSlot = /\b(?:from|join)\s+$/i.test(before);
		const qualifier = before.match(/\b(\w+)\.$/)?.[1];
		if (!tableSlot && !qualifier && !atColumnSlot(before) && !/\bqualify\s+$/i.test(before)) {
			if (before.endsWith('.') || (!text && !ctx.explicit)) return null;
			return result(words(['is null', 'is not null', 'in', 'not in', 'like', 'between', 'asc', 'desc', ...clauses]));
		}
		// Ignore relation-like text in strings and comments, retaining literal
		// arguments inside dbt's {{ ... }} expressions.
		const end = ended ? from : statement?.to ?? ctx.state.doc.length;
		let cursor = start;
		let visible = '';
		tree.iterate({ from: start, to: end, enter(n) {
			if (n.name === 'Braces') return false;
			if (n.name === 'String' || /Comment/.test(n.name)) {
				visible += ctx.state.sliceDoc(cursor, n.from) + ' ';
				cursor = n.to;
			}
		} });
		visible += ctx.state.sliceDoc(cursor, end);
		if (tableSlot) {
			const ctes = [...visible.matchAll(/(?:\bwith(?:\s+recursive)?|,)\s+(\w+)\s+as\s*\(/gi)]
				.map(m => ({ label: m[1], detail: 'CTE', type: 'class', boost: 10 }));
			return { from, options: [...ctes, ...refs().map(tableOption)], validFor: /^\w*$/ };
		}
		const doc = withRelations(visible, refs());
		if (qualifier) {
			const found = columnsAfter(qualifier, doc, refs());
			return result(found?.columns.map(c => ({ label: c.name, detail: c.dataType?.toLowerCase(), type: 'property' })) ?? []);
		}
		const columns = queryColumns(doc, refs()).map(c => ({
			label: c.column, detail: c.dataType?.toLowerCase(), info: c.table, type: 'property', boost: 5
		}));
		if (!text && !ctx.explicit) return result(columns);
		return result([...columns, ...words(['distinct', 'case', 'not', 'null', 'true', 'false', 'exists']), ...words(builtins, 'function')]);
	};
}
