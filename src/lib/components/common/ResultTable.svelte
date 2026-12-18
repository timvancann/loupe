<script lang="ts">
	// Virtualised result grid: fixed 24px rows, sticky header, mono cells. A header click sorts
	// (ascending, descending, off). Click selects a cell, Shift-click or drag selects a range, a
	// row number selects the row; Cmd-C copies the selection as TSV (Shift adds the header).
	import type { QueryResult } from '#lib/api.ts';
	import { MIN_COLUMN, MAX_COLUMN, resultWidths, cellText, inRange, isNumericColumn, nextSort, pick, rangeOf, sortedOrder, toTsv, type Cell, type Sort } from '#lib/table.ts';
	import { app } from '#lib/stores/app.svelte.ts';

	let { result }: { result: QueryResult } = $props();

	const ROW = 24;
	let scrollTop = $state(0);
	let height = $state(400);
	let sort = $state<Sort | null>(null);
	let anchor = $state<Cell | null>(null);
	let focus = $state<Cell | null>(null);
	let dragging = false;
	let resize: { pointer: number; x: number; width: number } | null = null;
	const automatic = $derived(resultWidths(result.columns, result.rows));
	const indexWidth = $derived(Math.max(36, 18 + String(result.rows.length).length * 8));
	let widths = $derived([...automatic]);
	const tableWidth = $derived(widths.reduce((sum, width) => sum + width, indexWidth));

	function setWidth(i: number, width: number) {
		widths = widths.map((w, j) => j === i ? Math.round(Math.max(MIN_COLUMN, Math.min(MAX_COLUMN, width))) : w);
	}

	function startResize(e: PointerEvent, i: number) {
		if (e.button !== 0 || !e.isPrimary) return;
		resize = { pointer: e.pointerId, x: e.clientX, width: widths[i] };
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		e.preventDefault();
	}

	function moveResize(e: PointerEvent, i: number) {
		if (resize?.pointer === e.pointerId) setWidth(i, resize.width + e.clientX - resize.x);
	}

	function resizeKey(e: KeyboardEvent, i: number) {
		const step = e.shiftKey ? 40 : 8;
		if (e.key === 'ArrowLeft') setWidth(i, widths[i] - step);
		else if (e.key === 'ArrowRight') setWidth(i, widths[i] + step);
		else if (e.key === 'Enter') setWidth(i, automatic[i]);
		else return;
		e.preventDefault();
		e.stopPropagation();
	}

	// a new result starts unsorted, with nothing selected
	$effect(() => {
		void result;
		resize = null;
		sort = null;
		anchor = focus = null;
	});

	// numeric columns align right: header, numbers and nulls alike
	const numeric = $derived(result.columns.map((_, i) => isNumericColumn(result.rows, i)));
	const order = $derived(sortedOrder(result.rows, sort));
	const range = $derived(anchor && focus ? rangeOf(anchor, focus) : null);
	const start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 10));
	const end = $derived(Math.min(result.rows.length, Math.ceil((scrollTop + height) / ROW) + 10));
	const slice = $derived(order.slice(start, end));

	function down(e: MouseEvent, row: number, col: number) {
		if (e.button !== 0) return;
		const cell = { row, col };
		if (e.shiftKey && anchor) focus = cell;
		else anchor = focus = cell;
		dragging = true;
	}

	function over(row: number, col: number) {
		if (dragging && anchor) focus = { row, col };
	}

	function selectRow(e: MouseEvent, row: number) {
		const last = result.columns.length - 1;
		if (e.shiftKey && anchor) {
			anchor = { row: anchor.row, col: 0 };
			focus = { row, col: last };
		} else {
			anchor = { row, col: 0 };
			focus = { row, col: last };
		}
	}

	async function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' && range) {
			anchor = focus = null;
			e.stopPropagation();
			return;
		}
		if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== 'c' || !range) return;
		e.preventDefault();
		const header = e.shiftKey ? result.columns.slice(range.left, range.right + 1) : undefined;
		const text = toTsv(pick(result.rows, order, range), header);
		const cells = (range.bottom - range.top + 1) * (range.right - range.left + 1);
		try {
			await navigator.clipboard.writeText(text);
			const what = cells === 1 ? 'the cell' : `${cells} cells as TSV`;
			app.notify(`Copied ${what}${header ? ' with headers' : ''}`);
		} catch (err) {
			app.error(err);
		}
	}

	const sortLabel = (i: number) => (sort?.col === i ? (sort.dir === 'asc' ? 'ascending' : 'descending') : 'none');
</script>

<svelte:window onmouseup={() => (dragging = false)} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
	class="wrap"
	tabindex="0"
	role="grid"
	aria-rowcount={result.rows.length}
	bind:clientHeight={height}
	onscroll={(e) => (scrollTop = (e.currentTarget as HTMLElement).scrollTop)}
	{onkeydown}
>
	<table class="grid mono" style:width="{tableWidth}px">
		<colgroup>
			<col style:width="{indexWidth}px" />
			{#each widths as width, i (i)}<col style:width="{width}px" />{/each}
		</colgroup>
		<thead>
			<tr>
				<th class="idx"></th>
				{#each result.columns as c, i (i)}
					<th aria-sort={sortLabel(i)}>
						<button class="sort" class:numhead={numeric[i]} onclick={() => (sort = nextSort(sort, i))} title="Sort by {c}">
							<span class="ellipsis">{c}</span><span class="dir" class:on={sort?.col === i}>{sort?.col === i ? (sort.dir === 'asc' ? '↑' : '↓') : '↕'}</span>
						</button>
						<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
						<div
							class="resize"
							role="separator"
							tabindex="0"
							aria-label="Resize {c}"
							aria-orientation="vertical"
							aria-valuemin={MIN_COLUMN}
							aria-valuemax={MAX_COLUMN}
							aria-valuenow={widths[i]}
							aria-valuetext="{widths[i]} pixels"
							title="Drag to resize. Double-click or press Enter to fit."
							onpointerdown={(e) => startResize(e, i)}
							onpointermove={(e) => moveResize(e, i)}
							onlostpointercapture={() => (resize = null)}
							ondblclick={() => setWidth(i, automatic[i])}
							onkeydown={(e) => resizeKey(e, i)}
						></div>
					</th>
				{/each}
			</tr>
		</thead>
		<tbody>
			{#if start > 0}<tr style:height="{start * ROW}px"><td colspan={result.columns.length + 1} class="pad"></td></tr>{/if}
			{#each slice as ri, k (ri)}
				{@const row = result.rows[ri]}
				{@const di = start + k}
				<tr>
					<td class="idx muted num" onmousedown={(e) => selectRow(e, di)}>{ri + 1}</td>
					{#each row as v, j (j)}
						<td
							class:null={v === null || v === undefined}
							class:numcell={numeric[j]}
							class:picked={inRange(range, di, j)}
							onmousedown={(e) => down(e, di, j)}
							onmouseenter={() => over(di, j)}
						>
							{cellText(v)}
						</td>
					{/each}
				</tr>
			{/each}
			{#if end < result.rows.length}<tr style:height="{(result.rows.length - end) * ROW}px"><td colspan={result.columns.length + 1} class="pad"></td></tr>{/if}
		</tbody>
	</table>
</div>

<style>
	.wrap {
		overflow: auto;
		height: 100%;
		min-height: 0;
		outline: none;
	}
	.wrap table.grid {
		table-layout: fixed;
	}
	td {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		font-variant-numeric: tabular-nums;
		cursor: cell;
		user-select: none;
	}
	.wrap table.grid th {
		font-family: var(--font-mono);
		padding: 0;
	}
	.resize {
		position: absolute;
		inset: 0 0 0 auto;
		width: 8px;
		cursor: col-resize;
		touch-action: none;
		user-select: none;
	}
	.resize::after {
		content: '';
		position: absolute;
		inset: 4px 1px 4px auto;
		width: 1px;
		background: var(--border);
	}
	.resize:is(:hover, :focus-visible, :active)::after {
		background: var(--accent);
		width: 2px;
		inset-block: 0;
	}
	.sort {
		display: flex;
		align-items: center;
		gap: 4px;
		width: 100%;
		height: var(--table-row);
		padding: 0 8px;
		border: none;
		background: none;
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}
	/* the label right, next to the numbers; the sort arrow before it */
	.sort.numhead {
		flex-direction: row-reverse;
		justify-content: flex-start;
	}
	.sort:hover {
		background: var(--raised);
	}
	.dir {
		color: var(--muted);
		opacity: 0.4;
		font-size: var(--fs-11);
	}
	.dir.on {
		opacity: 1;
		color: var(--text);
	}
	.idx {
		text-align: right;
		color: var(--muted);
		cursor: pointer;
	}
	.numcell {
		text-align: right;
	}
	.null {
		color: var(--muted);
		font-style: italic;
	}
	.picked {
		background: color-mix(in srgb, var(--accent) 18%, transparent);
	}
	.wrap table.grid .pad {
		padding: 0;
		border: none;
	}
</style>
