<script lang="ts">
	// Virtualised result grid: fixed 24px rows, sticky header, mono cells. A header click sorts
	// (ascending, descending, off). Click selects a cell, Shift-click or drag selects a range, a
	// row number selects the row; Cmd-C copies the selection as TSV (Shift adds the header).
	import type { QueryResult } from '#lib/api.ts';
	import { cellText, inRange, isNumericColumn, nextSort, pick, rangeOf, sortedOrder, toTsv, type Cell, type Sort } from '#lib/table.ts';
	import { app } from '#lib/stores/app.svelte.ts';

	let { result }: { result: QueryResult } = $props();

	const ROW = 24;
	let scrollTop = $state(0);
	let height = $state(400);
	let sort = $state<Sort | null>(null);
	let anchor = $state<Cell | null>(null);
	let focus = $state<Cell | null>(null);
	let dragging = false;

	// a new result starts unsorted, with nothing selected
	$effect(() => {
		void result;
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
	<table class="grid mono">
		<thead>
			<tr>
				<th class="idx"></th>
				{#each result.columns as c, i (i)}
					<th aria-sort={sortLabel(i)}>
						<button class="sort" class:numhead={numeric[i]} onclick={() => (sort = nextSort(sort, i))} title="Sort by {c}">
							{c}<span class="dir" class:on={sort?.col === i}>{sort?.col === i ? (sort.dir === 'asc' ? '↑' : '↓') : '↕'}</span>
						</button>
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
		width: auto;
	}
	td {
		white-space: nowrap;
		max-width: 360px;
		overflow: hidden;
		text-overflow: ellipsis;
		font-variant-numeric: tabular-nums;
		cursor: cell;
		user-select: none;
	}
	th {
		font-family: var(--font-mono);
		padding: 0;
	}
	th.idx {
		padding: 0 8px;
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
		width: 1%;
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
	.pad {
		padding: 0;
		border: none;
	}
</style>
