import { describe, expect, it } from 'vitest';
import type { TreeItem } from './api';
import { accelerator, BINDINGS, bindingGroups, bindingKeys, matchKey, paletteBindings, type KeyContext } from './keys';
import { BASE_KINDS, badgeTitle } from './changes';
import { buildTree, findFolder, problemOf, worse } from './tree';
import { pushRecent, RECENT_MAX, type RecentPage } from './recent';
import { fullCrumbs, inReveal, macroCrumbs, nodeCrumbs, onlySelf, runCrumbs } from './stores/crumbs';
import { lineLinks, linkIndex } from './codeLinks';

const item = (name: string, folder: string, status: string | null, type = 'model'): TreeItem => ({
	uniqueId: `${type}.p.${name}`,
	name,
	resourceType: type,
	folder,
	packageName: 'p',
	status
});

describe('status roll-up', () => {
	it('ranks error over warn over stale, fail as error', () => {
		expect(worse('stale', 'warn')).toBe('warn');
		expect(worse('error', 'warn')).toBe('error');
		expect(worse(null, 'stale')).toBe('stale');
		expect(worse('warn', null)).toBe('warn');
		expect(problemOf('fail')).toBe('error');
		expect(problemOf('success')).toBeNull();
		expect(problemOf('skipped')).toBe('skipped');
		expect(worse('skipped', 'stale')).toBe('skipped');
		expect(worse('skipped', 'warn')).toBe('warn');
	});

	it('rolls the worst child status up to folders and the type group', () => {
		const [g] = buildTree([item('a', 'marts/finance', 'success'), item('b', 'marts/finance', 'error'), item('c', 'marts', 'warn'), item('d', 'staging', 'stale'), item('e', 'staging', null)]);
		expect(g.root.status).toBe('error');
		const marts = g.root.folders.find((f) => f.name === 'marts')!;
		expect(marts.status).toBe('error');
		expect(marts.folders[0].status).toBe('error');
		expect(g.root.folders.find((f) => f.name === 'staging')!.status).toBe('stale');
	});

	it('keeps folders with no problem clean', () => {
		const [g] = buildTree([item('a', 'x', 'success'), item('b', 'x', 'pass')]);
		expect(g.root.status).toBeNull();
		expect(g.root.folders[0].status).toBeNull();
	});

	it('only problems keeps the error, warn and stale items and their folders', () => {
		const groups = buildTree([item('a', 'marts', 'success'), item('b', 'marts', 'fail'), item('c', 'staging', 'success'), item('s', '', 'warn', 'seed')], '', undefined, true);
		// a node skipped below the failure is a problem too
		const skipped = buildTree([item('b', 'marts', 'fail'), item('k', 'marts', 'skipped')], '', undefined, true);
		expect(skipped[0].root.folders[0].items.map((i) => i.name)).toEqual(['b', 'k']);
		expect(groups.map((g) => g.type)).toEqual(['model', 'seed']);
		expect(groups[0].root.folders.map((f) => f.name)).toEqual(['marts']);
		expect(groups[0].root.folders[0].items.map((i) => i.name)).toEqual(['b']);
		expect(groups[0].root.count).toBe(1);
	});

	it('finds a folder by its key', () => {
		const groups = buildTree([item('a', 'marts/finance', null), item('s', '', null, 'seed')]);
		expect(findFolder(groups, 'model/marts/finance')?.node.items[0].name).toBe('a');
		expect(findFolder(groups, 'seed')?.node.items[0].name).toBe('s');
		expect(findFolder(groups, 'model/nope')).toBeNull();
	});
});

describe('recent pages', () => {
	const p = (href: string, label = href): RecentPage => ({ href, label, trail: '' });
	it('puts the newest first and drops the earlier visit', () => {
		let list: RecentPage[] = [];
		for (const h of ['/a', '/b', '/c', '/a']) list = pushRecent(list, p(h));
		expect(list.map((x) => x.href)).toEqual(['/a', '/c', '/b']);
	});
	it('keeps the label of the latest visit', () => {
		const list = pushRecent([p('/a', 'old')], p('/a', 'new'));
		expect(list).toEqual([p('/a', 'new')]);
	});
	it('caps at 8', () => {
		let list: RecentPage[] = [];
		for (let i = 0; i < 12; i++) list = pushRecent(list, p(`/${i}`));
		expect(RECENT_MAX).toBe(8);
		expect(list).toHaveLength(8);
		expect(list[0].href).toBe('/11');
		expect(list.at(-1)!.href).toBe('/4');
	});
});

describe('breadcrumbs', () => {
	it('links every crumb of a resource', () => {
		const c = nodeCrumbs(1, item('fct_orders', 'marts/finance', null));
		expect(c.map((x) => x.label)).toEqual(['models', 'marts', 'finance', 'fct_orders']);
		expect(c[0].reveal).toEqual({ view: 'resources', key: 'model', label: 'models' });
		expect(c[2].reveal).toEqual({ view: 'resources', key: 'model/marts/finance', label: 'models / marts / finance' });
		expect(c[3].href).toBe('/project/1/node/model.p.fct_orders');
		expect(c.every((x) => x.href || x.reveal)).toBe(true);
	});
	it('reveals macro folders in the macro view', () => {
		const it: TreeItem = { uniqueId: 'macro.dbt_utils.star', name: 'star', resourceType: 'macro', folder: 'Packages/dbt_utils/sql', packageName: 'dbt_utils', status: null };
		const c = macroCrumbs(1, it);
		expect(c.map((x) => x.label)).toEqual(['Macros', 'Packages', 'dbt_utils', 'sql', 'star']);
		expect(c[3].reveal?.key).toBe('macro:Packages/dbt_utils/sql');
		expect(c[0].reveal).toMatchObject({ view: 'macros', key: null });
	});
	it('puts the section first: Runs / Run #12', () => {
		const c = fullCrumbs('/project/1/runs/12', 1, runCrumbs(1, 12));
		expect(c).toEqual([
			{ label: 'Runs', href: '/project/1/runs' },
			{ label: 'Run #12', href: '/project/1/runs/12' }
		]);
		expect(onlySelf(c, '/project/1/runs/12')).toBe(false);
		// a section page's lone crumb repeats the active tab
		expect(onlySelf(fullCrumbs('/project/1/sql', 1, []), '/project/1/sql')).toBe(true);
		expect(onlySelf(fullCrumbs('/project/1', 1, [{ label: 'Overview' }]), '/project/1')).toBe(true);
		expect(fullCrumbs('/project/1/sql', 1, [])).toEqual([{ label: 'SQL', href: '/project/1/sql' }]);
		expect(fullCrumbs('/project/1', 1, [])).toEqual([{ label: 'Overview', href: '/project/1' }]);
		expect(fullCrumbs('/project/1/node/x', 1, [{ label: 'x' }])).toEqual([{ label: 'x' }]);
		// a section name is a whole path segment
		expect(fullCrumbs('/project/1/runsx', 1, [])).toEqual([]);
	});
	it('tells whether an item sits in a revealed folder', () => {
		const r = { view: 'resources' as const, key: 'model/marts', label: '' };
		expect(inReveal(r, ['model', 'model/marts', 'model/marts/finance'])).toBe(true);
		expect(inReveal(r, ['model', 'model/staging'])).toBe(false);
		expect(inReveal({ ...r, key: null }, ['seed'])).toBe(true);
	});
});

describe('bindings', () => {
	const ctx: KeyContext = { inInput: false, model: false, pending: null };
	it('opens the shortcuts sheet with ?', () => {
		expect(matchKey({ key: '?', shiftKey: true }, ctx)).toEqual({ type: 'shortcuts' });
		expect(matchKey({ key: '?', shiftKey: true }, { ...ctx, inInput: true })).toBeNull();
	});
	it('switches run page tabs with number keys', () => {
		expect(matchKey({ key: '2' }, { ...ctx, tabs: true })).toEqual({ type: 'tab', index: 1 });
		expect(matchKey({ key: '2' }, ctx)).toBeNull();
		// model keys stay off a page that only has tabs
		expect(matchKey({ key: 'b' }, { ...ctx, tabs: true })).toBeNull();
		expect(matchKey({ key: '2', shiftKey: true }, { ...ctx, tabs: true })).toBeNull();
	});
	it('ignores Shift on letters unless the binding asks for it', () => {
		expect(matchKey({ key: 'B', shiftKey: true }, { ...ctx, model: true })).toBeNull();
		expect(matchKey({ key: 'b', metaKey: true, shiftKey: true }, ctx)).toBeNull();
	});
	it('has unique ids and an action for every non-local binding', () => {
		const ids = BINDINGS.map((b) => b.id);
		expect(new Set(ids).size).toBe(ids.length);
		for (const b of BINDINGS) if (b.when !== 'local' && b.when !== 'scope') expect(b.action, b.id).toBeDefined();
	});
	it('gives menu accelerators for modifier chords only', () => {
		const by = (id: string) => BINDINGS.find((b) => b.id === id)!;
		expect(accelerator(by('switch-project'))).toBe('CmdOrCtrl+Shift+O');
		expect(accelerator(by('search'))).toBe('CmdOrCtrl+K');
		expect(accelerator(by('shortcuts'))).toBeNull();
		expect(bindingKeys(by('search'), false)).toEqual([['Ctrl', 'K']]);
		expect(bindingKeys(by('model-tab'))).toEqual([['1 to 5']]);
	});
	it('selects the My dev base with 4, in the menu, the palette and the sheet (spec D9)', () => {
		const b = BINDINGS.find((x) => x.id === 'changes-my-dev')!;
		expect(b).toMatchObject({ label: 'Changes against My dev', group: 'Changes', menu: 'Go', chords: [{ key: '4' }] });
		expect(b.action).toEqual({ type: 'changesBase', kind: 'myDev' });
		// 1 to 4 are the bases, in switcher order, one key each
		const bases = BINDINGS.filter((x) => x.action && typeof x.action !== 'function' && x.action.type === 'changesBase');
		expect(bases.map((x) => x.chords[0].key)).toEqual(['1', '2', '3', '4']);
		expect(bases.map((x) => x.id)).toEqual(['changes-uncommitted', 'changes-branch', 'changes-production', 'changes-my-dev']);
		const changesRows = bindingGroups().find((g) => g.group === 'Changes')!.rows;
		expect(changesRows.flatMap((r) => r.bindings.map((x) => x.id))).toContain('changes-my-dev');
		// the page maps the key itself, from the same list
		expect(BASE_KINDS.find((k) => k.key === '4')?.kind).toBe('myDev');
		// one name for what My dev compares with, also in the badge tooltips
		expect(badgeTitle('modified', 'myDev')).toBe('modified vs your dev schema');
	});
	it('merges same-label rows and offers palette commands once each', () => {
		const everywhere = bindingGroups().find((g) => g.group === 'Everywhere')!;
		expect(everywhere.rows.find((r) => r.label === 'Search')!.bindings.map((b) => b.id)).toEqual(['search', 'search-slash']);
		const pal = paletteBindings().map((b) => b.id);
		expect(pal).toContain('toggle-live');
		expect(pal).toContain('shortcuts');
		expect(pal).not.toContain('search');
		expect(pal).not.toContain('pick-build');
	});
});

describe('code links', () => {
	const tree: TreeItem[] = [
		item('stg_orders', 'staging', null),
		{ uniqueId: 'source.p.raw.orders', name: 'orders', resourceType: 'source', folder: '', packageName: 'p', status: null },
		{ uniqueId: 'macro.p.cents_to_dollars', name: 'cents_to_dollars', resourceType: 'macro', folder: 'Project', packageName: 'p', status: null },
		{ uniqueId: 'macro.dbt.date_trunc', name: 'date_trunc', resourceType: 'macro', folder: 'dbt/dbt', packageName: 'dbt', status: null },
		{ uniqueId: 'macro.dbt_utils.star', name: 'star', resourceType: 'macro', folder: 'Packages/dbt_utils', packageName: 'dbt_utils', status: null },
		{ uniqueId: 'macro.p.star', name: 'star', resourceType: 'macro', folder: 'Project', packageName: 'p', status: null }
	];
	const ix = linkIndex(tree);
	const links = (s: string) => lineLinks(s, ix).map((l) => [s.slice(l.start, l.end), l.uniqueId]);

	it('links only inside Jinja', () => {
		expect(links("select * from ref('stg_orders')")).toEqual([]);
		expect(links("-- see source('raw', 'orders')")).toEqual([]);
		expect(links('select date_trunc(day, x), cents_to_dollars(y)')).toEqual([]);
		expect(links("x {{ ref('stg_orders') }} y ref('stg_orders')")).toEqual([["ref('stg_orders')", 'model.p.stg_orders']]);
		expect(lineLinks("ab {{ ref('stg_orders') }}", ix)[0].start).toBe(6);
	});

	it('links ref and source calls whole', () => {
		expect(links("{{ ref('stg_orders') }}")).toEqual([["ref('stg_orders')", 'model.p.stg_orders']]);
		expect(links('{{ ref("p", "stg_orders") }}')).toEqual([['ref("p", "stg_orders")', 'model.p.stg_orders']]);
		expect(links("{{ source('raw', 'orders') }}")).toEqual([["source('raw', 'orders')", 'source.p.raw.orders']]);
		expect(links("{{ ref('missing') }}")).toEqual([]);
	});
	it('links macro names, the project first, packages by prefix', () => {
		expect(links('{{ cents_to_dollars("amount") }}')).toEqual([['cents_to_dollars', 'macro.p.cents_to_dollars']]);
		expect(links('{{ star(ref("stg_orders")) }}')).toEqual([
			['star', 'macro.p.star'],
			['ref("stg_orders")', 'model.p.stg_orders']
		]);
		expect(links('{{ dbt_utils.star(x) }}')).toEqual([['dbt_utils.star', 'macro.dbt_utils.star']]);
		expect(links("{{ config(materialized='table') }}")).toEqual([]);
		expect(links('{{ adapter.dispatch("x")() }}')).toEqual([]);
	});
});
