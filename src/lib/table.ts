// Result grid logic for ResultTable: sorting, a rectangular cell selection, and copying as TSV
// or CSV. Pure functions.

export type SortDir = 'asc' | 'desc';
export interface Sort {
	col: number;
	dir: SortDir;
}

/** A cell's text in the grid and when copied: null shows as `null`, objects as JSON. */
export function cellText(v: unknown): string {
	return v === null || v === undefined ? 'null' : typeof v === 'object' ? JSON.stringify(v) : String(v);
}

/** Header click: ascending, then descending, then unsorted. */
export function nextSort(cur: Sort | null, col: number): Sort | null {
	if (!cur || cur.col !== col) return { col, dir: 'asc' };
	return cur.dir === 'asc' ? { col, dir: 'desc' } : null;
}

function compare(a: unknown, b: unknown): number {
	if (typeof a === 'number' && typeof b === 'number') return a - b;
	if (typeof a === 'boolean' && typeof b === 'boolean') return Number(a) - Number(b);
	return cellText(a).localeCompare(cellText(b), undefined, { numeric: true });
}

/** Row indexes in display order. Nulls go last in both directions; ties keep their order. */
export function sortedOrder(rows: unknown[][], sort: Sort | null): number[] {
	const order = rows.map((_, i) => i);
	if (!sort) return order;
	const sign = sort.dir === 'asc' ? 1 : -1;
	const isNull = (v: unknown) => v === null || v === undefined;
	return order.sort((i, j) => {
		const a = rows[i][sort.col];
		const b = rows[j][sort.col];
		if (isNull(a) || isNull(b)) return isNull(a) === isNull(b) ? i - j : isNull(a) ? 1 : -1;
		return sign * compare(a, b) || i - j;
	});
}

/** A cell by its position in the display (row in sorted order, column). */
export interface Cell {
	row: number;
	col: number;
}

/** The rectangle between the anchor and the focus, inclusive. */
export interface Range {
	top: number;
	bottom: number;
	left: number;
	right: number;
}

export function rangeOf(anchor: Cell, focus: Cell): Range {
	return {
		top: Math.min(anchor.row, focus.row),
		bottom: Math.max(anchor.row, focus.row),
		left: Math.min(anchor.col, focus.col),
		right: Math.max(anchor.col, focus.col)
	};
}

export function inRange(r: Range | null, row: number, col: number): boolean {
	return !!r && row >= r.top && row <= r.bottom && col >= r.left && col <= r.right;
}

/** The selected cells as rows of values, in display order. */
export function pick(rows: unknown[][], order: number[], r: Range): unknown[][] {
	const out: unknown[][] = [];
	for (let i = r.top; i <= r.bottom && i < order.length; i++) out.push(rows[order[i]].slice(r.left, r.right + 1));
	return out;
}

/** Tab-separated, as spreadsheets paste it. Tabs and newlines inside a value become spaces. */
export function toTsv(rows: unknown[][], header?: string[]): string {
	const line = (vals: unknown[]) => vals.map((v) => cellText(v).replace(/[\t\r\n]+/g, ' ')).join('\t');
	return [...(header ? [line(header)] : []), ...rows.map(line)].join('\n');
}

/** "12 rows", or "first 100 rows (limit)" when the rows filled the limit and there may be more. */
export function rowCount(r: { rows: unknown[]; truncated: boolean }): string {
	const n = r.rows.length;
	if (r.truncated) return `first ${n} rows (limit)`;
	return `${n} ${n === 1 ? 'row' : 'rows'}`;
}

/** Whether a column holds numbers: every non-null value is one (and there is at least one). */
export function isNumericColumn(rows: unknown[][], col: number): boolean {
	let seen = false;
	for (const r of rows) {
		const v = r[col];
		if (v === null || v === undefined) continue;
		if (typeof v !== 'number') return false;
		seen = true;
	}
	return seen;
}

/** RFC 4180 CSV with a header row; null is an empty field. */
export function toCsv(header: string[], rows: unknown[][]): string {
	const field = (v: unknown) => {
		const s = v === null || v === undefined ? '' : cellText(v);
		return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
	};
	return [header, ...rows].map((r) => r.map(field).join(',')).join('\r\n');
}

export const MIN_COLUMN = 56;
export const MAX_COLUMN = 4096;
const AUTO_LIMIT = 360;

// IBM Plex Mono at 12px advances 7.2px. Avoid a DOM or canvas measurement per cell.
// Allow two positions for wide fallback glyphs. Long values hit the cap immediately.
function textWidth(text: string): number {
	if (text.length >= 100) return AUTO_LIMIT;
	const wide = text.match(/[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\uff01-\uff60]/g);
	return Math.ceil((text.length + (wide?.length ?? 0)) * 7.2);
}

/** Fixed widths for the entire result, including cells outside the virtual window. */
export function resultWidths(columns: string[], rows: unknown[][]): number[] {
	// Include horizontal padding, sort arrow and space for the resize handle.
	const widths = columns.map(c => Math.min(AUTO_LIMIT, Math.max(MIN_COLUMN, textWidth(c) + 36)));
	for (const row of rows) {
		for (let i = 0; i < widths.length; i++) {
			if (widths[i] === AUTO_LIMIT) continue;
			widths[i] = Math.min(AUTO_LIMIT, Math.max(widths[i], textWidth(cellText(row[i])) + 18));
		}
	}
	return widths;
}
