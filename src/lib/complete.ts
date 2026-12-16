// Command bar completion: where the cursor is in a dbt command line, what fits there, and fuzzy
// ranking. Pure functions; CommandBar.svelte owns the dropdown.

import type { Completions } from './api';

export type Kind =
	| 'command'
	| 'flag'
	| 'method'
	| 'tag'
	| 'path'
	| 'package'
	| 'value'
	| 'selector'
	| 'target'
	| 'macro'
	| (string & {}); // node resource types: model, source, seed, ...

export interface Candidate {
	/** What the dropdown shows. */
	label: string;
	/** What replaces the word being completed. */
	insert: string;
	kind: Kind;
	/** Muted text on the right, e.g. the file path. */
	detail?: string;
	/** Add a space after accepting (commands, flags, finished values). */
	space?: boolean;
}

export interface Completion {
	items: Candidate[];
	/** The range of the input that `insert` replaces. */
	start: number;
	end: number;
	/** The text typed so far in that range (up to the cursor). */
	query: string;
}

// ---- tokens ----

export interface Token {
	text: string;
	start: number;
	end: number;
	/** Has an unterminated or any quote: never completed. */
	quoted: boolean;
}

/** Splits on whitespace outside quotes. */
export function tokenize(s: string): Token[] {
	const out: Token[] = [];
	let i = 0;
	while (i < s.length) {
		while (i < s.length && /\s/.test(s[i])) i++;
		if (i >= s.length) break;
		const start = i;
		let quote: string | null = null;
		let quoted = false;
		while (i < s.length && (quote || !/\s/.test(s[i]))) {
			const c = s[i];
			if (quote) {
				if (c === quote) quote = null;
			} else if (c === '"' || c === "'") {
				quote = c;
				quoted = true;
			}
			i++;
		}
		out.push({ text: s.slice(start, i), start, end: i, quoted });
	}
	return out;
}

// ---- what dbt takes ----

export const COMMANDS: { name: string; detail: string }[] = [
	{ name: 'build', detail: 'run, test, seed and snapshot' },
	{ name: 'run', detail: 'run models' },
	{ name: 'test', detail: 'run tests' },
	{ name: 'seed', detail: 'load seed files' },
	{ name: 'snapshot', detail: 'run snapshots' },
	{ name: 'compile', detail: 'compile SQL' },
	{ name: 'show', detail: 'preview a query' },
	{ name: 'parse', detail: 'parse the project' },
	{ name: 'ls', detail: 'list resources' },
	{ name: 'list', detail: 'list resources' },
	{ name: 'source', detail: 'source freshness' },
	{ name: 'docs', detail: 'generate or serve docs' },
	{ name: 'clone', detail: 'clone nodes from state' },
	{ name: 'retry', detail: 'rerun failed nodes' },
	{ name: 'run-operation', detail: 'run a macro' },
	{ name: 'debug', detail: 'check the connection' },
	{ name: 'deps', detail: 'install packages' },
	{ name: 'clean', detail: 'remove target folders' },
	{ name: 'init', detail: 'start a project' }
];

const SUBCOMMANDS: Record<string, string[]> = {
	source: ['freshness'],
	docs: ['generate', 'serve']
};

const SELECT_FLAGS = ['--select', '-s', '--exclude', '--models', '-m'];
const TARGET_FLAGS = ['--target', '-t'];
/** Flags that take a value loupe doesn't complete. */
const VALUE_FLAGS = ['--inline', '--vars', '--state', '--defer-state', '--threads', '--limit', '--profile', '--project-dir', '--profiles-dir', '--output', '-o', '--output-keys', '--args', '--target-path'];

const COMMON = ['--target', '--vars', '--threads', '--profile', '--project-dir', '--profiles-dir', '--debug', '--fail-fast'];
const SELECTING = ['--select', '--exclude', '--selector', '--resource-type', '--defer', '--state', '--favor-state', '--empty'];
const FLAGS: Record<string, string[]> = {
	build: [...SELECTING, '--full-refresh', '--store-failures', '--indirect-selection', '--exclude-resource-type'],
	run: [...SELECTING, '--full-refresh'],
	test: [...SELECTING, '--store-failures', '--indirect-selection'],
	seed: [...SELECTING, '--full-refresh', '--show'],
	snapshot: SELECTING,
	compile: [...SELECTING, '--inline', '--output'],
	show: ['--select', '--inline', '--limit', '--output', '--defer', '--state', '--favor-state'],
	ls: [...SELECTING, '--output', '--output-keys'],
	list: [...SELECTING, '--output', '--output-keys'],
	source: ['--select', '--exclude', '--selector', '--output'],
	clone: [...SELECTING, '--full-refresh'],
	retry: [],
	'run-operation': ['--args'],
	docs: ['--select', '--exclude', '--no-compile', '--empty-catalog'],
	parse: [],
	debug: ['--config-dir'],
	deps: ['--upgrade', '--lock'],
	clean: [],
	init: []
};
const SHORT: Record<string, string> = { '--select': '-s', '--target': '-t' };

export const METHODS = ['tag', 'path', 'package', 'config.materialized', 'resource_type', 'source', 'exposure', 'test_type', 'test_name', 'state', 'result', 'fqn', 'file'];
const RESOURCE_TYPES = ['model', 'seed', 'snapshot', 'source', 'test', 'unit_test', 'exposure', 'analysis', 'metric', 'semantic_model', 'saved_query'];
const STATE = ['modified', 'modified.body', 'modified.configs', 'modified.relation', 'modified.persisted_descriptions', 'modified.macros', 'modified.contract', 'new', 'old', 'unmodified'];
const TEST_TYPES = ['generic', 'singular', 'unit', 'data'];
const RESULTS = ['error', 'fail', 'warn', 'success', 'skipped'];

const EMPTY: Completions = { nodes: [], tags: [], folders: [], packages: [], materializations: [], selectors: [], macros: [], targets: [] };

// ---- fuzzy ----

/** Higher is better; null when `q` is not a subsequence of `s`. Case-insensitive. Prefix and
 * word-start matches and runs of consecutive characters score higher; shorter targets win ties. */
export function fuzzyScore(q: string, s: string): number | null {
	if (!q) return 0;
	const ql = q.toLowerCase();
	const sl = s.toLowerCase();
	if (sl.startsWith(ql)) return 1000 - s.length;
	const at = sl.indexOf(ql);
	if (at >= 0) return 700 + (isBoundary(sl, at) ? 100 : 0) - s.length;
	let score = 0;
	let prev = -2;
	let j = 0;
	for (let i = 0; i < sl.length && j < ql.length; i++) {
		if (sl[i] !== ql[j]) continue;
		score += i === prev + 1 ? 8 : 1;
		if (isBoundary(sl, i)) score += 6;
		prev = i;
		j++;
	}
	return j === ql.length ? score * 4 - s.length : null;
}

function isBoundary(s: string, i: number): boolean {
	return i === 0 || /[_.\-/:]/.test(s[i - 1]);
}

/** Candidates matching `q`, best first (stable for equal scores), at most `limit`. */
export function rank(q: string, items: Candidate[], limit = 50, key: (c: Candidate) => string = (c) => c.insert): Candidate[] {
	const scored: { c: Candidate; s: number; i: number }[] = [];
	items.forEach((c, i) => {
		const s = fuzzyScore(q, key(c));
		if (s != null) scored.push({ c, s, i });
	});
	if (q) scored.sort((a, b) => b.s - a.s || a.i - b.i);
	return scored.slice(0, limit).map((x) => x.c);
}

// ---- selectors ----

/** Splits a selector word into graph operators around its core: `2+orders+` gives
 * prefix `2+`, core `orders`, suffix `+`; `@x` gives prefix `@`. */
export function splitOperators(word: string): { prefix: string; core: string; suffix: string } {
	const pre = /^(@|\d*\+)?/.exec(word)![0];
	const rest = word.slice(pre.length);
	const suf = /(\+\d*)?$/.exec(rest)![0];
	return { prefix: pre, core: rest.slice(0, rest.length - suf.length), suffix: suf };
}

function selectorCandidates(core: string, data: Completions): Candidate[] {
	const colon = core.indexOf(':');
	if (colon < 0) {
		const nodes: Candidate[] = data.nodes.map((n) => ({ label: n.selector, insert: n.selector, kind: n.resourceType, detail: n.path ?? undefined }));
		const methods: Candidate[] = METHODS.map((m) => ({ label: `${m}:`, insert: `${m}:`, kind: 'method' }));
		const pkgs: Candidate[] = data.packages.map((p) => ({ label: p, insert: p, kind: 'package', detail: 'package' }));
		return [...methods, ...nodes, ...pkgs];
	}
	const method = core.slice(0, colon);
	const value = core.slice(colon + 1);
	const vals = (list: string[], kind: Kind, detail?: string): Candidate[] => list.map((v) => ({ label: v, insert: `${method}:${v}`, kind, detail }));
	switch (method) {
		case 'tag':
			return vals(data.tags, 'tag');
		case 'path':
		case 'file': {
			if (value.endsWith('/')) {
				// Typing a folder and a slash: its subfolders.
				const depth = value.split('/').length;
				return vals(data.folders.filter((f) => f.startsWith(value) && f.split('/').length === depth), 'path');
			}
			return vals(data.folders, 'path');
		}
		case 'package':
			return vals(data.packages, 'package');
		case 'config.materialized':
			return vals(data.materializations, 'value');
		case 'resource_type':
			return vals(RESOURCE_TYPES, 'value');
		case 'source': {
			const names = data.nodes.filter((n) => n.resourceType === 'source').map((n) => n.selector.slice('source:'.length));
			const srcs = [...new Set(names.map((n) => n.split('.')[0]))];
			return [...vals(srcs, 'source'), ...vals(names, 'source')];
		}
		case 'exposure':
			return vals(data.nodes.filter((n) => n.resourceType === 'exposure').map((n) => n.name), 'exposure');
		case 'test_type':
			return vals(TEST_TYPES, 'value');
		case 'state':
			return vals(STATE, 'value');
		case 'result':
			return vals(RESULTS, 'value');
		case 'fqn':
			return [...vals(data.nodes.filter((n) => !n.selector.includes(':')).map((n) => n.name), 'model'), ...vals(data.packages, 'package')];
		default:
			return [];
	}
}

// ---- the whole line ----

/** What to suggest for `text` with the cursor at `cursor`. */
export function complete(text: string, cursor: number, data: Completions = EMPTY): Completion {
	const none: Completion = { items: [], start: cursor, end: cursor, query: '' };
	const all = tokenize(text);
	const skip = all[0]?.text === 'dbt' && all[0].end < cursor ? 1 : 0;
	const tokens = all.slice(skip);
	let idx = tokens.findIndex((t) => t.start <= cursor && cursor <= t.end);
	let cur: Token;
	if (idx < 0) {
		idx = tokens.filter((t) => t.end < cursor).length;
		cur = { text: '', start: cursor, end: cursor, quoted: false };
	} else {
		cur = tokens[idx];
	}
	if (cur.quoted) return none;
	const before = tokens.slice(0, idx);
	const typed = cur.text.slice(0, cursor - cur.start);
	const word = (items: Candidate[], key?: (c: Candidate) => string, q = typed): Completion => ({
		items: rank(q, items, 50, key),
		start: cur.start,
		end: cur.end,
		query: typed
	});

	// Position 1: the subcommand.
	if (idx === 0) return word(COMMANDS.map((c) => ({ label: c.name, insert: c.name, kind: 'command', detail: c.detail, space: true })));
	const cmd = before[0].text;
	if (idx === 1 && SUBCOMMANDS[cmd] && !typed.startsWith('-'))
		return word(SUBCOMMANDS[cmd].map((s) => ({ label: s, insert: s, kind: 'command', space: true })));
	if (idx === 1 && cmd === 'run-operation' && !typed.startsWith('-'))
		return word(data.macros.map((m) => ({ label: m, insert: m, kind: 'macro', space: true })));

	// The flag this word belongs to: the nearest flag before it.
	const prevFlag = [...before].reverse().find((t) => t.text.startsWith('-'));
	const prev = before.at(-1);
	if (!typed.startsWith('-')) {
		if (prev && TARGET_FLAGS.includes(prev.text)) return word(data.targets.map((t) => ({ label: t, insert: t, kind: 'target', space: true })));
		if (prev?.text === '--selector') return word(data.selectors.map((s) => ({ label: s, insert: s, kind: 'selector', space: true })));
		if (prev && (prev.text === '--resource-type' || prev.text === '--exclude-resource-type'))
			return word(RESOURCE_TYPES.map((r) => ({ label: r, insert: r, kind: 'value', space: true })));
		if (prev && VALUE_FLAGS.includes(prev.text)) return none;
		if (prevFlag && SELECT_FLAGS.includes(prevFlag.text)) return selectorWord(cur, cursor, data);
	}
	// Otherwise flags for the subcommand (also on an empty word after it).
	const flags = [...(FLAGS[cmd] ?? SELECTING), ...COMMON];
	const used = new Set(before.map((t) => t.text));
	const items: Candidate[] = [...new Set(flags)]
		.filter((f) => !used.has(f) || f === '--select' || f === '--exclude')
		.map((f) => ({ label: SHORT[f] ? `${f}, ${SHORT[f]}` : f, insert: f, kind: 'flag', space: true }));
	if (typed && !typed.startsWith('-')) return none;
	return word(items, (c) => c.insert.replace(/^-+/, ''), typed.replace(/^-+/, ''));
}

/** A selector word: complete the comma part under the cursor, keeping graph operators. */
function selectorWord(cur: Token, cursor: number, data: Completions): Completion {
	const rel = cursor - cur.start;
	const partStart = cur.text.lastIndexOf(',', rel - 1) + 1;
	const nextComma = cur.text.indexOf(',', rel);
	const partEnd = nextComma < 0 ? cur.text.length : nextComma;
	const part = cur.text.slice(partStart, partEnd);
	const { prefix, core } = splitOperators(part);
	const coreStart = cur.start + partStart + prefix.length;
	const coreEnd = coreStart + core.length;
	const query = core.slice(0, Math.min(Math.max(cursor - coreStart, 0), core.length));
	const items = selectorCandidates(query, data);
	// Rank on the value after the method, so `tag:fin` matches `tag:finance` by "fin".
	const colon = query.indexOf(':');
	const q = colon < 0 ? query : query.slice(colon + 1);
	const key = (c: Candidate) => (colon < 0 ? c.insert : c.insert.slice(colon + 1));
	let ranked = rank(q, items, 50, key);
	if (colon < 0) {
		// Method prefixes lead only once the word clearly starts one (`tag`, `pat`); otherwise
		// node names come first.
		const lead = (c: Candidate) => c.kind === 'method' && q.length >= 3 && c.insert.startsWith(q);
		ranked = [...ranked.filter(lead), ...ranked.filter((c) => !lead(c) && c.kind !== 'method'), ...ranked.filter((c) => c.kind === 'method' && !lead(c))];
	}
	return { items: ranked, start: coreStart, end: coreEnd, query };
}

/** The input after accepting `c`, and where the cursor goes. */
export function accept(line: string, comp: Completion, c: Candidate): { text: string; cursor: number } {
	let ins = c.insert;
	const after = line.slice(comp.end);
	if (c.space && !after.startsWith(' ')) ins += ' ';
	const text = line.slice(0, comp.start) + ins + after;
	const cursor = comp.start + ins.length + (c.space && after.startsWith(' ') ? 1 : 0);
	return { text, cursor };
}
