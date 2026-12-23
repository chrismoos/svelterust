import { defineConfig, devices } from '@playwright/test';

const port = Number(process.env.PORT ?? 3931);

export default defineConfig({
	testDir: 'tests',
	testMatch: /\.spec\.ts$/,
	fullyParallel: false,
	workers: 1,
	retries: 0,
	use: { baseURL: `http://127.0.0.1:${port}`, trace: 'off' },
	projects: [
		{ name: 'chromium', use: { ...devices['Desktop Chrome'] } },
		{ name: 'no-js', use: { ...devices['Desktop Chrome'], javaScriptEnabled: false } }
	],
	webServer: {
		// Release binaries embed the build when they compile, so the server reads it from disk.
		command: 'cargo run -q --release',
		url: `http://127.0.0.1:${port}/rust/health`,
		env: { PORT: String(port), SVELTERUST_BUILD_DIR: 'build', RUST_LOG: 'warn' },
		reuseExistingServer: false,
		timeout: 600_000
	}
});
