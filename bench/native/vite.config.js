import { defineConfig } from 'vite';
import { svelterust } from 'svelterust/vite';

export default defineConfig({
	plugins: [svelterust()],
	server: { fs: { allow: ['..'] } }
});
