import { defineConfig, devices } from '@playwright/test';

const port = Number(process.env.PORT ?? 3911);
const base_port = port + 1;
const proxy_port = port + 2;
const static_port = port + 3;
// Release binaries embed the build when they compile, so the servers read it from disk instead.
const run = 'cargo run -q --release';

export default defineConfig({
	testDir: 'tests',
	fullyParallel: false,
	workers: 1,
	retries: 0,
	use: {
		baseURL: `http://127.0.0.1:${port}`,
		trace: 'off'
	},
	projects: [
		{ name: 'chromium', use: { ...devices['Desktop Chrome'] }, testIgnore: /base-path|proxy-mount|static-site|dev\/|preview\// },
		{
			name: 'static-site',
			use: { ...devices['Desktop Chrome'], baseURL: `http://127.0.0.1:${static_port}` },
			testMatch: /static-site/
		},
		{
			name: 'proxy-mount',
			use: { ...devices['Desktop Chrome'], baseURL: `http://127.0.0.1:${proxy_port}` },
			testMatch: /proxy-mount/
		},
		{
			name: 'base-path',
			use: { ...devices['Desktop Chrome'], baseURL: `http://127.0.0.1:${base_port}` },
			testMatch: /base-path/
		}
	],
	webServer: [
		{
			command: run,
			url: `http://127.0.0.1:${port}/robots.txt`,
			env: { PORT: String(port), SVELTERUST_BUILD_DIR: 'build', PUBLIC_SITE_NAME: 'Runtime name', DEMO_RUNTIME_SECRET: 'runtime value', RUST_LOG: 'warn' },
			reuseExistingServer: false,
			timeout: 300_000
		},
		{
			command: run,
			url: `http://127.0.0.1:${base_port}/app/robots.txt`,
			env: { PORT: String(base_port), SVELTERUST_BUILD_DIR: 'build-base', RUST_LOG: 'warn' },
			reuseExistingServer: false,
			timeout: 300_000
		},
		{
			command: 'node tests/support/static-host.mjs',
			url: `http://127.0.0.1:${static_port}/robots.txt`,
			env: { STATIC_PORT: String(static_port), SITE_DIR: 'site' },
			reuseExistingServer: false
		},
		{
			command: 'node tests/support/prefix-proxy.mjs',
			url: `http://127.0.0.1:${proxy_port}/health`,
			env: { PROXY_PORT: String(proxy_port), TARGET_PORT: String(port) },
			reuseExistingServer: false
		}
	]
});
