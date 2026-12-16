import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Tauri serves the built SPA from disk: every route falls back to index.html
			adapter: adapter({ fallback: 'index.html' })
		})
	],
	// Tauri expects a fixed port and its own error output
	clearScreen: false,
	server: { port: 5173, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
	test: { include: ['src/**/*.test.ts'], css: { include: [/\.css\?raw$/] } }
});
