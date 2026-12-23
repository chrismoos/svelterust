import { defineConfig } from 'vite';
import adapter from 'svelterust/adapter-static';
import { svelterust } from 'svelterust/vite';

export default defineConfig({
	plugins: [
		svelterust({
			out: 'build-static',
			adapter: adapter({ pages: 'site', fallback: '200.html' }),
			svelte: { compilerOptions: { experimental: { async: true } } }
		})
	]
});
