<script lang="ts">
	// Read-only SQL/Jinja view (CodeMirror, highlighting only). With `links` (the Code tab's source
	// view), ref(), source() and macro calls inside Jinja link to what they name (ruling 17).
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { Compartment } from '@codemirror/state';
	import { EditorState, EditorView, viewerExtensions } from '#lib/codemirror.ts';
	import { linkIndex } from '#lib/codeLinks.ts';
	import { codeLinks } from '#lib/codeLinksView.ts';
	import { app } from '#lib/stores/app.svelte.ts';
	import { macroHref, nodeHref } from '#lib/paths.ts';

	let { code, lang = 'sql', links = false }: { code: string; lang?: 'sql' | 'yaml'; links?: boolean } = $props();
	let host: HTMLDivElement;
	let view: EditorView | undefined = $state.raw();
	const linkSlot = new Compartment();

	function open(uniqueId: string, kind: string) {
		const pid = app.projectId;
		if (pid != null) goto(kind === 'macro' ? macroHref(pid, uniqueId) : nodeHref(pid, uniqueId));
	}

	onMount(() => {
		view = new EditorView({ parent: host, state: EditorState.create({ doc: code, extensions: [viewerExtensions(lang), linkSlot.of([])] }) });
		return () => view?.destroy();
	});

	// Links follow the project's resources: rebuilt when the tree loads or changes.
	$effect(() => {
		const ext = links ? codeLinks(linkIndex(app.tree), open) : [];
		view?.dispatch({ effects: linkSlot.reconfigure(ext) });
	});

	$effect(() => {
		const doc = code;
		if (view && view.state.doc.toString() !== doc)
			view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: doc } });
	});
</script>

<div class="code" bind:this={host}></div>

<style>
	.code {
		height: 100%;
		min-height: 0;
		overflow: hidden;
	}
	.code :global(.cm-editor) {
		height: 100%;
	}
</style>
