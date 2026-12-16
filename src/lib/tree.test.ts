import { describe, expect, it } from 'vitest';
import type { TreeItem } from './api';
import { ancestorKeys, buildMacroTree, buildTree, macroItem } from './tree';

const item = (resourceType: string, name: string, folder: string): TreeItem => ({
	uniqueId: `${resourceType}.p.${name}`,
	name,
	resourceType,
	folder,
	packageName: 'p',
	status: null
});

const items = [
	item('model', 'orders', 'marts'),
	item('macro', 'star', 'Packages/dbt_utils/sql'),
	item('macro', 'table', 'dbt/dbt/materializations'),
	item('macro', 'keys', 'Project'),
	item('macro', 'cents', 'Project/money')
];

describe('macro tree', () => {
	it('keeps macros out of the resource tree', () => {
		expect(buildTree(items).map((g) => g.type)).toEqual(['model']);
	});

	it('groups macros as project, packages, dbt', () => {
		const g = buildMacroTree(items);
		expect(g.map((x) => x.type)).toEqual(['macro:Project', 'macro:Packages', 'macro:dbt']);
		expect(g[0].root.items.map((i) => i.name)).toEqual(['keys']);
		expect(g[0].root.folders[0].name).toBe('money');
		expect(g[1].root.folders[0].name).toBe('dbt_utils');
	});

	it('reveals a macro under its group', () => {
		expect(ancestorKeys(macroItem(items[1]))).toEqual(['macro:Packages', 'macro:Packages/dbt_utils', 'macro:Packages/dbt_utils/sql']);
	});

	it('filters macros by name', () => {
		expect(buildMacroTree(items, 'sta').map((x) => x.type)).toEqual(['macro:Packages']);
	});
});
