<script lang="ts">
	// Decorative icons always accompany a visible label.
	const paths = {
		overview: 'M2 2h5v5H2zM11 2h5v5h-5zM2 11h5v5H2zM11 11h5v5h-5z',
		runs: 'M2 4v5l4-2.5zM9 4h7M9 9h7M2 14h14',
		sql: 'M5.5 5 1.5 9l4 4M12.5 5l4 4-4 4M10.5 3l-3 12',
		lineage: 'M1.5 2h4v4h-4zM1.5 12h4v4h-4zM12.5 7h4v4h-4zM5.5 4C10 4 8 9 12.5 9M5.5 14C10 14 8 9 12.5 9',
		changes: 'M6 4a2 2 0 1 1-4 0 2 2 0 1 1 4 0M6 14a2 2 0 1 1-4 0 2 2 0 1 1 4 0M16 5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M4 6v6M14 7c0 6-10 1-10 5',
		health: 'M1 9h4l2.5-6 3.5 12 2.5-6H17',
		search: 'M13 7.5a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0M11.5 11.5 16 16'
	};
	let { name }: { name: keyof typeof paths } = $props();
</script>

<svg width="16" height="16" viewBox="0 0 18 18" fill="none" stroke="currentColor"
	stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
	<path d={paths[name]} />
</svg>
