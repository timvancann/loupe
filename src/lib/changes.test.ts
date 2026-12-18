import { describe, expect, it } from 'vitest';
import type { ChangeNode, ImpactFlag, ImpactNode } from './api';
import {
	badgeText, badgeTitle, buildableRoots, chipCounts, chipText, depthSummary, filterImpact, groupByDepth, lineageHref, needsConfirm, orderRoots, rows,
	selectorOf, sortImpact, testsCell, windowRange
} from './changes';
import { mockDefaultChangeSet } from './mock';

const imp = (name: string, depth: number, flags: ImpactFlag[] = []): ImpactNode => ({
	uniqueId: `model.p.${name}`,
	name,
	resourceType: 'model',
	materialization: 'table',
	depth,
	via: ['a'],
	tests: { total: flags.includes('untested') ? 0 : 1, failing: 0, run: 0 },
	latestStatus: null,
	flags
});
const root = (name: string, change: ChangeNode['change']): ChangeNode => ({
	uniqueId: `model.p.${name}`,
	name,
	resourceType: 'model',
	change,
	path: null,
	renamedFrom: null,
	columnChanges: [],
	latestStatus: null,
	tests: { total: 0, failing: 0, run: 0 }
});

describe('changes: sorting and grouping', () => {
	it('sorts failing, then incremental, then no tests, then name', () => {
		const out = sortImpact([imp('z', 1), imp('b', 1, ['untested']), imp('c', 1, ['incremental']), imp('d', 1, ['failing']), imp('a', 1)]);
		expect(out.map((n) => n.name)).toEqual(['d', 'c', 'b', 'a', 'z']);
	});
	it('a failing incremental node sorts above a failing one by name', () => {
		const out = sortImpact([imp('a', 1, ['failing']), imp('b', 1, ['failing', 'incremental'])]);
		expect(out.map((n) => n.name)).toEqual(['b', 'a']);
	});
	it('groups by depth in order and counts failing', () => {
		const g = groupByDepth([imp('x', 3, ['failing']), imp('y', 1), imp('z', 3)]);
		expect(g.map((x) => x.depth)).toEqual([1, 3]);
		expect(g[1].failing).toBe(1);
		expect(depthSummary(g[1])).toBe('Depth 3: 2 nodes, 1 failing');
		expect(depthSummary(g[0])).toBe('Depth 1: 1 node');
	});
	it('orders deleted and disabled roots last', () => {
		const out = orderRoots([root('d', 'deleted'), root('m', 'modified'), root('o', 'disabled'), root('a', 'added')]);
		expect(out.map((r) => r.change)).toEqual(['modified', 'added', 'deleted', 'disabled']);
		expect(buildableRoots(out).map((r) => r.name)).toEqual(['m', 'a']);
	});
});

describe('changes: chips', () => {
	const set = mockDefaultChangeSet();
	it('counts the buildable roots, downstream and each flag present', () => {
		const c = chipCounts(set);
		expect(c[0]).toMatchObject({ chip: 'changed', count: 3 });
		expect(c[1]).toMatchObject({ chip: 'downstream', count: 40 });
		const failing = c.find((x) => x.chip === 'failing')!;
		expect(failing.count).toBe(set.impact.filter((n) => n.flags.includes('failing')).length);
		expect(chipText(c[0])).toBe('3 changed');
		expect(chipText(failing)).toMatch(/^failing \d+$/);
	});
	it('drops flags that never occur', () => {
		expect(chipCounts({ ...set, impact: [imp('a', 1)] }).map((c) => c.chip)).toEqual(['changed', 'downstream']);
	});
	it('filters the impact list', () => {
		const list = [imp('a', 1, ['incremental']), imp('b', 2)];
		expect(filterImpact(list, null)).toHaveLength(2);
		expect(filterImpact(list, 'downstream')).toHaveLength(2);
		expect(filterImpact(list, 'changed')).toHaveLength(0);
		expect(filterImpact(list, 'incremental').map((n) => n.name)).toEqual(['a']);
	});
});

describe('changes: rows', () => {
	const set = mockDefaultChangeSet();
	it('opens depth 1 only, with the unmapped line collapsed', () => {
		const r = rows(set, null, new Set([1]), false);
		const kinds = r.map((x) => x.kind);
		expect(kinds.filter((k) => k === 'root')).toHaveLength(5);
		expect(kinds.filter((k) => k === 'unmapped')).toHaveLength(1);
		expect(kinds.filter((k) => k === 'file')).toHaveLength(0);
		const groups = r.filter((x) => x.kind === 'group');
		expect(groups.map((g) => g.kind === 'group' && g.open)).toEqual([true, false, false, false]);
		expect(r.filter((x) => x.kind === 'impact')).toHaveLength(set.impact.filter((n) => n.depth === 1).length);
	});
	it('a flag chip hides the Changed section and opens every group', () => {
		const r = rows(set, 'untested', new Set([1]), false);
		expect(r.some((x) => x.kind === 'root')).toBe(false);
		expect(r.filter((x) => x.kind === 'impact')).toHaveLength(set.impact.filter((n) => n.flags.includes('untested')).length);
	});
	it('the changed chip shows only the Changed section, files open', () => {
		const r = rows(set, 'changed', new Set([1]), true);
		expect(r.some((x) => x.kind === 'group')).toBe(false);
		expect(r.filter((x) => x.kind === 'file')).toHaveLength(1);
	});
});

describe('changes: build and links', () => {
	it('confirms above 50 nodes', () => {
		expect(needsConfirm(50)).toBe(false);
		expect(needsConfirm(51)).toBe(true);
	});
	it('takes the selector list from the command, without defer flags', () => {
		expect(selectorOf('build -s a+ b+ --defer --favor-state --state /p')).toBe('a+ b+');
		expect(selectorOf('build --select source:raw.orders+ exposure:k')).toBe('source:raw.orders+ exposure:k');
		expect(selectorOf('')).toBe('');
	});
	it('opens lineage on the first buildable root and carries the others', () => {
		const href = lineageHref(1, [root('gone', 'deleted'), root('a', 'modified'), root('b', 'added')]);
		expect(href).toBe('/project/1/node/model.p.a?tab=lineage&roots=model.p.b');
		expect(lineageHref(1, [root('a', 'modified')])).toBe('/project/1/node/model.p.a?tab=lineage');
		expect(lineageHref(1, [])).toBeNull();
	});
	it('windows only above the threshold', () => {
		expect(windowRange(150, 0, 500, 28)).toEqual([0, 150]);
		expect(windowRange(400, 28 * 100, 28 * 20, 28)).toEqual([90, 130]);
	});
	it('badges say what they compare with', () => {
		expect(badgeText('disabled')).toBe('Off');
		expect(badgeText('added')).toBe('A');
		expect(badgeTitle('modified', 'branch')).toBe('modified vs merge base');
		expect(badgeTitle('added', 'uncommitted')).toBe('new vs HEAD');
		expect((['added', 'modified', 'deleted', 'renamed', 'disabled'] as const).map(badgeText)).toEqual(['A', 'M', 'D', 'R', 'Off']);
		expect(badgeTitle('disabled', 'production')).toBe('disabled vs production manifest');
		expect(badgeTitle('renamed', 'branch')).toBe('renamed vs merge base');
	});
});

describe('changes: tests cell', () => {
	const c = (total: number, failing: number, run: number) => testsCell({ total, failing, run });
	it('says how the attached tests did', () => {
		expect(c(0, 0, 0)).toMatchObject({ status: null, text: 'no tests', muted: true });
		expect(c(4, 0, 0)).toMatchObject({ status: 'never', text: '4 not run', muted: true });
		expect(c(4, 1, 2)).toMatchObject({ status: 'fail', text: '1 of 4 fail' });
		expect(c(4, 0, 3)).toMatchObject({ status: 'pass', text: '3 of 4 pass' });
		expect(c(4, 0, 4)).toMatchObject({ status: 'pass', text: '4 pass', muted: false });
	});
});
