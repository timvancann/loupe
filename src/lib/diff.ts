// Unified diff text (git diff) to rows for the Changes page's diff panel.

export type DiffKind = 'add' | 'del' | 'ctx' | 'hunk';

export interface DiffLine {
	kind: DiffKind;
	/** line number on the base side (del, ctx) */
	old: number | null;
	/** line number on the working tree side (add, ctx) */
	new: number | null;
	text: string;
}

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/;

/**
 * Rows of every hunk; the file headers (diff --git, index, ---, +++, mode lines) are dropped, the
 * hunk header keeps only its section text (the function or CTE git found). `\ No newline at end
 * of file` is dropped too.
 */
export function parseDiff(text: string): DiffLine[] {
	const out: DiffLine[] = [];
	let o = 0;
	let n = 0;
	let inHunk = false;
	for (const line of text.split('\n')) {
		const h = HUNK.exec(line);
		if (h) {
			o = Number(h[1]);
			n = Number(h[2]);
			inHunk = true;
			out.push({ kind: 'hunk', old: null, new: null, text: h[3] });
			continue;
		}
		if (!inHunk || line.startsWith('\\')) continue;
		if (line.startsWith('diff --git ')) {
			inHunk = false;
			continue;
		}
		const c = line[0];
		const body = line.slice(1);
		if (c === '+') out.push({ kind: 'add', old: null, new: n++, text: body });
		else if (c === '-') out.push({ kind: 'del', old: o++, new: null, text: body });
		else if (c === ' ') out.push({ kind: 'ctx', old: o++, new: n++, text: body });
	}
	return out;
}

/** Added and removed line counts. */
export function diffStat(lines: DiffLine[]): { added: number; removed: number } {
	let added = 0;
	let removed = 0;
	for (const l of lines) {
		if (l.kind === 'add') added++;
		else if (l.kind === 'del') removed++;
	}
	return { added, removed };
}

/** For a diff without hunks: what git said instead (a pure rename or a mode change), else null. */
export function headerNote(text: string): string | null {
	if (/^rename from /m.test(text)) return 'Renamed without content changes.';
	if (/^old mode /m.test(text)) return 'Only the file mode changed.';
	return null;
}
