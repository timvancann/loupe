<script lang="ts">
	// The only editable text in loupe: SQL with ref()/source() completion. Cmd+Enter runs.
	import { onMount } from 'svelte';
	import type { RefName } from '#lib/api.ts';
	import { Compartment } from '@codemirror/state';
	import { EditorState, EditorView, dialectExtensions, editorExtensions } from '#lib/codemirror.ts';

	let { adapter, value = $bindable(''), refs, onrun }: { adapter: string; value: string; refs: RefName[]; onrun: () => void } = $props();
	let host: HTMLDivElement;
	let view: EditorView | undefined = $state.raw();
	const dialect = new Compartment();

	onMount(() => {
		view = new EditorView({
			parent: host,
			state: EditorState.create({
				doc: value,
				extensions: editorExtensions({
					dialect: dialect.of([]),
					onRun: () => onrun(),
					onChange: (d) => (value = d),
					placeholder: "select * from {{ ref('model_name') }}"
				})
			})
		});
		view.focus();
		return () => view?.destroy();
	});

	// The target can arrive after the draft. Preserve focus and undo history.
	$effect(() => {
		const extensions = dialectExtensions(adapter, () => refs);
		view?.dispatch({ effects: dialect.reconfigure(extensions) });
	});

	$effect(() => {
		const v = value;
		if (view && view.state.doc.toString() !== v) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } });
	});
</script>

<div class="ed" bind:this={host}></div>

<style>
	.ed {
		height: 100%;
		overflow: hidden;
		background: var(--surface);
	}
	.ed :global(.cm-editor) {
		height: 100%;
	}
</style>
