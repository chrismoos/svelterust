import { defineConfig, devices } from '@playwright/test';

const port = Number(process.env.PORT ?? 3931);

export default defineConfig({
	testDir: 'tests/dev',
	workers: 1,
	use: { baseURL: `http://127.0.0.1:${port}`, trace: 'off' },
	projects: [{ name: 'dev', use: { ...devices['Desktop Chrome'] } }],
	webServer: {
		command: 'node ../../packages/svelterust/bin/svelterust.js dev',
		url: `http://127.0.0.1:${port}/robots.txt`,
		env: { PORT: String(port), VITE_PORT: String(port + 1), RUST_LOG: 'warn' },
		reuseExistingServer: false,
		timeout: 300_000
	}
});
