<script lang="ts">
	// `?`: every key binding, read from keys.ts (ruling 10). Escape, `?` or a click outside closes it.
	import { app } from '#lib/stores/app.svelte.ts';
	import { bindingGroups, bindingKeys } from '#lib/keys.ts';

	const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
	const groups = bindingGroups();

	const close = () => (app.shortcutsOpen = false);

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape' || e.key === '?') {
			e.preventDefault();
			e.stopPropagation();
			close();
		}
	}

	function autofocus(el: HTMLElement) {
		el.focus();
	}
</script>

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" onclick={close}></div>
<div class="sheet" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title" tabindex="-1" use:autofocus>
	<div class="head">
		<h2 id="shortcuts-title">Keyboard shortcuts</h2>
		<button class="ghost" onclick={close}>Close <kbd>Esc</kbd></button>
	</div>
	<div class="groups">
		{#each groups as g (g.group)}
			<section>
				<h3>{g.group}</h3>
				<dl>
					{#each g.rows as r (r.label)}
						<dt>{r.label}</dt>
						<dd>
							{#each r.bindings.flatMap((b) => bindingKeys(b, isMac)) as keys, i (i)}
								{#if i > 0}<span class="muted or">or</span>{/if}
								{#each keys as k, j (j)}<kbd>{k}</kbd>{/each}
							{/each}
						</dd>
					{/each}
				</dl>
			</section>
		{/each}
	</div>
</div>

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.12);
		z-index: 40;
	}
	.sheet {
		position: fixed;
		top: 56px;
		left: 50%;
		transform: translateX(-50%);
		width: min(860px, calc(100vw - 32px));
		max-height: calc(100vh - 112px);
		overflow: auto;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		box-shadow: var(--shadow-overlay);
		z-index: 41;
		padding: 12px 20px 20px;
		outline: none;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 8px;
	}
	h2 {
		font-size: var(--fs-15);
	}
	.groups {
		columns: 2 360px;
		column-gap: 32px;
	}
	section {
		break-inside: avoid;
		margin-bottom: 16px;
	}
	h3 {
		font-size: var(--fs-12);
		color: var(--muted);
		font-weight: 500;
		margin: 0 0 6px;
		padding-bottom: 4px;
		border-bottom: 1px solid var(--border-subtle);
	}
	dl {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: 4px 16px;
		margin: 0;
	}
	dt {
		font-size: var(--fs-13);
	}
	dd {
		margin: 0;
		display: flex;
		gap: 3px;
		align-items: center;
		justify-content: flex-end;
		white-space: nowrap;
	}
	.or {
		font-size: var(--fs-11);
		padding: 0 2px;
	}
</style>
