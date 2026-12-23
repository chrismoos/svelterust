import { defineConfig } from 'vite';
import { svelterust } from 'svelterust/vite';

export default defineConfig({
	plugins: [svelterust({ out: 'build-base', paths: { base: '/app' }, svelte: { compilerOptions: { experimental: { async: true } } } })]
});
