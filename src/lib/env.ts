// Environment variables in the command bar's env popover.
import type { EnvSource, EnvVar } from './api';

const LABELS: Record<EnvSource, string> = {
	override: 'override',
	dotenv: '.env',
	process: "loupe's environment",
	default: 'env_var default',
	unset: 'unset'
};

export const sourceLabel = (s: EnvSource) => LABELS[s];

/** "was DEV_DB from .env" under an override; secret values stay out. */
export function underOverride(v: EnvVar): string {
	if (v.source !== 'override') return '';
	if (v.baseSource === 'unset') return v.fallback ? `${v.fallback} without it` : 'unset without it';
	if (v.secret || v.baseValue == null) return `was set in ${LABELS[v.baseSource]}`;
	return `was ${v.baseValue} from ${LABELS[v.baseSource]}`;
}

/** Name or value contains the text, case ignored. */
export function filterVars(vars: EnvVar[], q: string): EnvVar[] {
	const t = q.trim().toLowerCase();
	if (!t) return vars;
	return vars.filter((v) => v.name.toLowerCase().includes(t) || (v.value ?? '').toLowerCase().includes(t));
}

export const validEnvName = (n: string) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(n.trim());
