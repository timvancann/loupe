import { describe, expect, it } from 'vitest';
import type { Completions } from './api';
import { accept, complete, fuzzyScore, splitOperators, tokenize } from './complete';

const data: Completions = {
	nodes: [
		{ name: 'fct_orders', resourceType: 'model', path: 'models/marts/fct_orders.sql', selector: 'fct_orders' },
		{ name: 'stg_orders', resourceType: 'model', path: 'models/staging/stg_orders.sql', selector: 'stg_orders' },
		{ name: 'orders', resourceType: 'source', path: 'models/sources.yml', selector: 'source:raw.orders' },
		{ name: 'kpis', resourceType: 'exposure', path: 'models/exposures.yml', selector: 'exposure:kpis' }
	],
	tags: ['daily', 'finance'],
	folders: ['models', 'models/l4', 'models/l4/innovatie', 'models/l4/nfinance', 'models/l4/nfinance/deep', 'models/staging'],
	packages: ['shop', 'dbt_utils'],
	materializations: ['table', 'view'],
	selectors: ['nightly'],
	macros: ['grant_select'],
	targets: ['dev', 'prod']
};

/** Completes at the `|` in `s`. */
const at = (s: string) => {
	const cursor = s.indexOf('|');
	const text = s.replace('|', '');
	return { text, c: complete(text, cursor, data) };
};
const labels = (s: string) => at(s).c.items.map((i) => i.insert);

describe('tokenize', () => {
	it('keeps quoted --vars in one token', () => {
		const t = tokenize(`build --vars '{"a": 1, "b": 2}' -s x`);
		expect(t.map((x) => x.text)).toEqual(['build', '--vars', `'{"a": 1, "b": 2}'`, '-s', 'x']);
		expect(t[2].quoted).toBe(true);
	});
});

describe('complete', () => {
	it('suggests subcommands first, with or without a leading dbt', () => {
		expect(labels('bu|')[0]).toBe('build');
		expect(labels('dbt ru|')[0]).toBe('run');
		expect(labels('|')).toContain('run-operation');
		expect(labels('source fr|')).toEqual(['freshness']);
	});
	it('suggests flags for the subcommand, not ones already used', () => {
		expect(labels('build --fu|')[0]).toBe('--full-refresh');
		expect(labels('run --sel|')[0]).toBe('--select');
		expect(labels('build --full-refresh --fu|')).not.toContain('--full-refresh');
		expect(labels('show --|')).toContain('--limit');
	});
	it('completes node names after -s, sources and exposures with their method', () => {
		expect(labels('build -s fct|')[0]).toBe('fct_orders');
		expect(labels('build -s ord|')).toEqual(expect.arrayContaining(['fct_orders', 'stg_orders', 'source:raw.orders']));
		expect(labels('build --select kp|')[0]).toBe('exposure:kpis');
		expect(labels('ls -s tag|')[0]).toBe('tag:');
	});
	it('keeps graph operators around the completed word', () => {
		const { text, c } = at('build -s 2+fct|+ --full-refresh');
		expect(c.items[0].insert).toBe('fct_orders');
		const r = accept(text, c, c.items[0]);
		expect(r.text).toBe('build -s 2+fct_orders+ --full-refresh');
		expect(r.cursor).toBe('build -s 2+fct_orders'.length);
		const at2 = at('build -s @stg|');
		expect(accept(at2.text, at2.c, at2.c.items[0]).text).toBe('build -s @stg_orders');
	});
	it('completes with the cursor mid-string', () => {
		const { text, c } = at('build -s st|g_x -t dev');
		expect(c.query).toBe('st');
		expect(accept(text, c, c.items[0]).text).toBe('build -s stg_orders -t dev');
	});
	it('completes method values', () => {
		expect(labels('build -s tag:fin|')).toEqual(['tag:finance']);
		expect(labels('build -s config.materialized:|')).toEqual(['config.materialized:table', 'config.materialized:view']);
		expect(labels('build -s path:models/l4/|').sort()).toEqual(['path:models/l4/innovatie', 'path:models/l4/nfinance']);
		expect(labels('build -s state:mod|')[0]).toBe('state:modified');
		expect(labels('build -s test_type:|')).toContain('test_type:unit');
		expect(labels('build -s source:|')).toEqual(['source:raw', 'source:raw.orders']);
	});
	it('completes the comma part under the cursor', () => {
		const { text, c } = at('build -s tag:daily,config.materialized:t|');
		expect(c.items.map((i) => i.insert)).toEqual(['config.materialized:table']);
		expect(accept(text, c, c.items[0]).text).toBe('build -s tag:daily,config.materialized:table');
	});
	it('keeps selecting after several -s values', () => {
		expect(labels('build -s a stg|')[0]).toBe('stg_orders');
	});
	it('completes targets, selectors, resource types and macros', () => {
		expect(labels('build -t p|')).toEqual(['prod']);
		expect(labels('build --target |')).toEqual(['dev', 'prod']);
		expect(labels('build --selector n|')).toEqual(['nightly']);
		expect(labels('ls --resource-type sn|')[0]).toBe('snapshot');
		expect(labels('run-operation gr|')).toEqual(['grant_select']);
	});
	it('never completes inside quotes or after value flags', () => {
		expect(labels(`build --vars '{"a|`)).toEqual([]);
		expect(labels('build --threads |')).toEqual([]);
		expect(labels('show --inline |')).toEqual([]);
	});
	it('adds a space after commands and flags but not selector values', () => {
		const a = at('bu|');
		expect(accept(a.text, a.c, a.c.items[0]).text).toBe('build ');
		const b = at('build -s fct|');
		expect(accept(b.text, b.c, b.c.items[0]).text).toBe('build -s fct_orders');
	});
});

describe('fuzzy', () => {
	it('ranks prefix over substring over subsequence', () => {
		const p = fuzzyScore('ord', 'orders')!;
		const s = fuzzyScore('ord', 'fct_orders')!;
		const q = fuzzyScore('fo', 'fct_orders')!;
		expect(p).toBeGreaterThan(s);
		expect(s).toBeGreaterThan(q);
		expect(fuzzyScore('xyz', 'orders')).toBeNull();
	});
	it('splits graph operators', () => {
		expect(splitOperators('3+a+2')).toEqual({ prefix: '3+', core: 'a', suffix: '+2' });
		expect(splitOperators('@a')).toEqual({ prefix: '@', core: 'a', suffix: '' });
		expect(splitOperators('tag:x')).toEqual({ prefix: '', core: 'tag:x', suffix: '' });
	});
});
