import type { BuildCheck, BuildEstimate, ChangeSet } from './api';
import { formatDuration } from './format';

export const states: Record<BuildCheck['state'], string> = {
	verified: 'Built and passed',
	untested: 'Built without data tests',
	incomplete: 'Tests incomplete',
	failed: 'Build or test failed',
	stale: 'Definition changed',
	unavailable: 'Verification unavailable',
	unknown: 'No recent build',
	indirect: 'Check downstream'
};

export function defaultBuild(set: ChangeSet) {
	const pending = recommendation(set).pending;
	return pending < set.plan.checks.length ? 'outstanding' : 'changed';
}

export function recommendation(set: ChangeSet) {
	const pending = set.plan.checks.filter(c => !['verified', 'untested', 'indirect'].includes(c.state)).length;
	const indirect = set.plan.checks.some(c => c.state === 'indirect');
	const risk = set.impact.some(n => n.flags.includes('failing')) || set.roots.some(n => n.columnChanges?.length);
	if (set.impact.length && (indirect || risk)) {
		return { pending, which: 'impacted', reason: indirect ? 'Some changes need downstream builds.' : 'Column changes or downstream failures warrant a wider check.' };
	}
	if (pending) return { pending, which: pending === set.plan.checks.length ? 'changed' : 'outstanding', reason: 'Build the changes that still need a successful check.' };
	return { pending, which: null, reason: indirect ? 'Review changes that cannot be built directly.' : 'No outstanding builds. Models without tests still need review.' };
}

export function estimateText(e: BuildEstimate) {
	if (!e.timed) return 'No timing history';
	const range = e.parallel === e.serial ? formatDuration(e.serial) : `${formatDuration(e.parallel)}–${formatDuration(e.serial)}`;
	return e.timed < e.total ? `${range} for ${e.timed}/${e.total} tasks` : range;
}
