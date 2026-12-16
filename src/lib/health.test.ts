import { describe, expect, it } from 'vitest';
import type { DriftRow, FreshnessHistory, HealthState } from './api';
import { driftCounts, driftFolders, filterDrift, formatSecs, freshnessLimits, freshnessLineFrom, groupDrift, healthChips, sectionOf, statusLines } from './health';
import { mockCall } from './mock';

const row = (name: string, kind: DriftRow['kind'], column: string, path = `models/marts/${name}.sql`): DriftRow => ({
	uniqueId: `model.p.${name}`,
	name,
	path,
	kind,
	column,
	yamlType: null,
	warehouseType: null
});

const rows: DriftRow[] = [
	row('b', 'undocumented', 'z'),
	row('b', 'typeDiffers', 'y'),
	row('a', 'notBuilt', 'x', 'models/staging/a.sql'),
	row('c', 'missingInWarehouse', 'w', 'models/marts/finance/c.sql'),
	row('b', 'missingInWarehouse', 'v')
];

describe('health: drift', () => {
	it('hides undocumented unless picked', () => {
		expect(filterDrift(rows, null, null).some((r) => r.kind === 'undocumented')).toBe(false);
		expect(filterDrift(rows, 'undocumented', null).map((r) => r.column)).toEqual(['z']);
	});
	it('filters by folder, subfolders included', () => {
		expect(filterDrift(rows, null, 'models/marts').map((r) => r.column).sort()).toEqual(['v', 'w', 'y']);
		expect(filterDrift(rows, null, 'models/staging').map((r) => r.column)).toEqual(['x']);
		expect(driftFolders(rows)).toEqual(['models/marts', 'models/marts/finance', 'models/staging']);
	});
	it('groups by model, worst kind first, rows by kind then column', () => {
		const g = groupDrift(rows);
		expect(g.map((x) => x.name)).toEqual(['b', 'c', 'a']);
		expect(g[0].rows.map((r) => r.kind)).toEqual(['missingInWarehouse', 'typeDiffers', 'undocumented']);
	});
	it('counts per kind', () => {
		expect(driftCounts(rows)).toEqual({ missingInWarehouse: 2, typeDiffers: 1, notBuilt: 1, undocumented: 1 });
	});
});

describe('health: lines and chips', () => {
	it('formats limits', () => {
		expect(formatSecs(26 * 3600)).toBe('26h');
		expect(formatSecs(3 * 86400)).toBe('3d');
		expect(formatSecs(600)).toBe('10 min');
		expect(freshnessLimits({ uniqueId: 's', name: 's', status: 'warn', maxLoadedAt: null, ageSecs: 26 * 3600, warnAfter: 24 * 3600, errorAfter: 48 * 3600 })).toBe(
			'26h old, warn after 24h, error after 2d'
		);
		expect(freshnessLimits({ uniqueId: 's', name: 's', status: 'error', maxLoadedAt: null, ageSecs: 270 * 3600, warnAfter: 26 * 3600, errorAfter: 50 * 3600 })).toBe(
			'11d old, warn after 26h, error after 50h'
		);
	});
	it('a line per check; not run is a never glyph, unconfigured freshness has none', async () => {
		const h = await mockCall<HealthState>('get_health', { projectId: 1 });
		const l = statusLines(h);
		// the mock's configs come from the source nodes: 2 of 3 sources have one, never run here
		expect(l.map((x) => x.glyph)).toEqual(['success', 'never', 'warn']);
		expect(l[1].text).toBe('not run');
		expect(statusLines({ ...h, freshnessConfigured: 0 })[1]).toMatchObject({ glyph: 'none', text: 'not configured on any of 3 sources' });
		expect(statusLines({ ...h, connection: null })[0]).toMatchObject({ glyph: 'never', text: 'not run' });
	});
	it('the Freshness line follows the source shown: a synced source reads its latest checks', async () => {
		const h = await mockCall<HealthState>('get_health', { projectId: 1 });
		const hist = await mockCall<FreshnessHistory>('get_freshness_history', { projectId: 1 });
		const prod = freshnessLineFrom(hist, 'prod')!;
		expect(prod).toMatchObject({ section: 'freshness', glyph: 'stale', text: 'prod: 1 stale (error), 1 pass' });
		expect(statusLines(h, prod)[1]).toBe(prod);
		expect(freshnessLineFrom(hist, 'local')).toBeNull();
		expect(freshnessLineFrom(hist, 'nowhere')).toBeNull();
		expect(freshnessLineFrom(null, 'prod')).toBeNull();
	});
	it('maps the catalog refresh to Drift', () => {
		expect(sectionOf('catalog')).toBe('drift');
		expect(sectionOf('connection')).toBe('connection');
	});
	it('chips only for breakage', async () => {
		const h = await mockCall<HealthState>('get_health', { projectId: 1 });
		expect(healthChips(h, 'model.jaffle.fct_orders')).toEqual([{ text: '1 column missing in warehouse', glyph: 'warn', section: 'drift' }]);
		expect(healthChips(h, 'model.jaffle.dim_customers')).toEqual([]);
		const fresh: HealthState = {
			...h,
			freshness: {
				kind: 'freshness',
				ranAt: '',
				status: 'warn',
				summary: '',
				payload: { unconfigured: 0, rows: [{ uniqueId: 'source.s', name: 's', status: 'warn', maxLoadedAt: null, ageSecs: 26 * 3600, warnAfter: null, errorAfter: null }] }
			}
		};
		expect(healthChips(fresh, 'source.s')).toEqual([{ text: 'freshness warn 26h', glyph: 'warn', section: 'freshness' }]);
		expect(healthChips(null, 'x')).toEqual([]);
	});
});
