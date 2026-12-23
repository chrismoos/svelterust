import { defineConfig, devices } from '@playwright/test';

const port = Number(process.env.PORT ?? 3951);

export default defineConfig({
	testDir: 'tests/preview',
	workers: 1,
	use: { baseURL: `http://127.0.0.1:${port}`, trace: 'off' },
	projects: [{ name: 'preview', use: { ...devices['Desktop Chrome'] } }],
	webServer: {
		command: `npx vite preview --port ${port} --strictPort --host 127.0.0.1`,
		url: `http://127.0.0.1:${port}/robots.txt`,
		env: { SVELTERUST_PREVIEW_PORT: String(port + 1), RUST_LOG: 'warn' },
		reuseExistingServer: false,
		timeout: 600_000
	}
});
