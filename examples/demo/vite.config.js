import { defineConfig } from 'vite';
import { svelterust } from 'svelterust/vite';

export default defineConfig({
	plugins: [
		svelterust({
			svelte: { compilerOptions: { experimental: { async: true } } }
		})
	]
});
