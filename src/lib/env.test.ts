import { describe, expect, it } from 'vitest';
import type { EnvVar } from './api';
import { filterVars, sourceLabel, underOverride, validEnvName } from './env';

const v = (o: Partial<EnvVar>): EnvVar => ({
	name: 'DB',
	secret: false,
	source: 'dotenv',
	value: 'DEV_DB',
	baseSource: 'dotenv',
	baseValue: 'DEV_DB',
	default: null,
	fallback: null,
	files: [],
	uses: 1,
	...o
});

describe('env', () => {
	it('says what an override replaced, without secret values', () => {
		expect(underOverride(v({}))).toBe('');
		expect(underOverride(v({ source: 'override', value: 'PROD_DB' }))).toBe('was DEV_DB from .env');
		expect(underOverride(v({ source: 'override', baseSource: 'unset', baseValue: null }))).toBe('unset without it');
		expect(underOverride(v({ source: 'override', baseSource: 'unset', baseValue: null, fallback: 'target.database' }))).toBe(
			'target.database without it'
		);
		expect(underOverride(v({ name: 'PW', secret: true, source: 'override', value: null, baseValue: null }))).toBe('was set in .env');
		expect(sourceLabel('process')).toBe("loupe's environment");
	});

	it('filters on name and value', () => {
		const vars = [v({}), v({ name: 'SCHEMA', value: 'dev_sample' }), v({ name: 'PW', secret: true, value: null })];
		expect(filterVars(vars, 'sample').map((x) => x.name)).toEqual(['SCHEMA']);
		expect(filterVars(vars, 'db').map((x) => x.name)).toEqual(['DB']);
		expect(filterVars(vars, ' ').length).toBe(3);
	});

	it('checks names', () => {
		expect(validEnvName('DBT_X')).toBe(true);
		expect(validEnvName('1X')).toBe(false);
		expect(validEnvName('A-B')).toBe(false);
	});
});
