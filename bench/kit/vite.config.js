import node from '@sveltejs/adapter-node';
import { sveltekit } from '@sveltejs/kit/vite';
import rust from 'svelterust/adapter';
import { defineConfig } from 'vite';

const target = process.env.BENCH_ADAPTER ?? 'rust';

export default defineConfig({
	plugins: [
		sveltekit({
			adapter: target === 'node' ? node({ out: 'build-node' }) : rust()
		})
	]
});
