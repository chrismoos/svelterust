import { expect, test } from '@playwright/test';
import { hydrated } from './helpers';

test.describe('server rendering', () => {
	test('renders data from a Rust load into the HTML', async ({ request }) => {
		const res = await request.get('/', { headers: { accept: 'text/html' } });
		expect(res.status()).toBe(200);
		expect(res.headers()['x-powered-by']).toBe('svelterust');
		const html = await res.text();
		expect(html).toContain('Hello from a Rust load function');
		expect(html).toContain('<title>SvelteRust</title>');
		expect(html).toContain('<meta name="generator" content="Runtime name" />');
		expect(html).toMatch(/<link href="\.\/_app\/immutable\/entry\/start\.[\w-]+\.js" rel="modulepreload">/);
	});

	test('imported assets get hashed URLs that both builds agree on', async ({ page, request }) => {
		await page.goto('/');
		const src = await page.getByTestId('logo').getAttribute('src');
		expect(src).toMatch(/^\.\/_app\/immutable\/assets\/ferris\.[\w-]+\.svg$/);
		const res = await request.get(new URL(src!, 'http://x/').pathname);
		expect(res.status()).toBe(200);
		expect(res.headers()['content-type']).toBe('image/svg+xml');
	});

	test('SetHeaders in a Rust load reaches the response', async ({ request }) => {
		const res = await request.get('/blog');
		expect(res.headers()['x-blog-posts']).toBe('2');
	});

	test('works with JavaScript disabled', async ({ browser }) => {
		const context = await browser.newContext({ javaScriptEnabled: false });
		const page = await context.newPage();
		await page.goto('/blog/hello-world');
		await expect(page.getByTestId('post-title')).toHaveText('Hello, world');
		await expect(page.getByTestId('post-list').locator('li')).toHaveCount(3);
		await context.close();
	});

	test('hydrates so event handlers run', async ({ page }) => {
		const errors: string[] = [];
		page.on('pageerror', (e) => errors.push(e.message));
		await page.goto('/');
		await hydrated(page);
		await page.getByTestId('counter').click();
		await page.getByTestId('counter').click();
		await expect(page.getByTestId('counter')).toHaveText('Clicked 2 times');
		expect(errors).toEqual([]);
	});

	test('serves static files with validators and immutable assets with long caching', async ({ request }) => {
		const robots = await request.get('/robots.txt');
		expect(robots.headers()['cache-control']).toBe('no-cache');
		const etag = robots.headers()['etag'];
		expect(etag).toBeTruthy();
		const again = await request.get('/robots.txt', { headers: { 'if-none-match': etag } });
		expect(again.status()).toBe(304);

		const html = await (await request.get('/')).text();
		const start = /\/_app\/immutable\/entry\/start\.[\w-]+\.js/.exec(html)![0];
		const asset = await request.get(start);
		expect(asset.headers()['cache-control']).toBe('public, max-age=31536000, immutable');
		expect(asset.headers()['content-type']).toContain('javascript');
	});
});

test.describe('page options', () => {
	test('ssr = false sends an empty shell and renders in the browser', async ({ page, request }) => {
		const html = await (await request.get('/spa')).text();
		expect(html).not.toContain('Client-only');
		await page.goto('/spa');
		await expect(page.getByTestId('spa')).toContainText('Window width when it loaded');
	});

	test('CSR = false sends no JavaScript', async ({ request }) => {
		const html = await (await request.get('/static-page')).text();
		expect(html).toContain('The server sends HTML and CSS only');
		expect(html).not.toContain('<script');
		expect(html).not.toContain('modulepreload');
	});

	test('cargo run -- prerender writes pages the server serves from the build', async ({ request }) => {
		const html = await (await request.get('/about')).text();
		expect(html).toContain('data-testid="building">cargo run -- prerender');
		const post = await (await request.get('/blog/hello-world')).text();
		expect(post).toContain('Hello, world');
	});

	test('prerendered pages are rendered once and served from memory', async ({ request }) => {
		const first = await (await request.get('/about')).text();
		const second = await (await request.get('/about')).text();
		expect(second).toBe(first);
	});

	test('TRAILING_SLASH = Always redirects to the slash form', async ({ page }) => {
		const res = await page.request.get('/slash', { maxRedirects: 0 });
		expect(res.status()).toBe(308);
		expect(res.headers()['location']).toBe('/slash/');
		await page.goto('/slash');
		await expect(page.getByTestId('slash')).toHaveText('/slash/');
	});

	test('trailing slashes are removed by default', async ({ request }) => {
		const res = await request.get('/about/?x=1', { maxRedirects: 0 });
		expect(res.status()).toBe(308);
		expect(res.headers()['location']).toBe('/about?x=1');
	});
});

test.describe('environment', () => {
	test('private variables reach Rust at build time and at runtime, never the page', async ({ request }) => {
		const info = await (await request.get('/api/server-info')).json();
		expect(info).toEqual({
			static_secret: 'from-dotenv',
			runtime_secret: 'runtime value',
			public_seen_as_private: null,
			client: '127.0.0.1'
		});
		const html = await (await request.get('/env')).text();
		expect(html).not.toContain('from-dotenv');
		expect(html).not.toContain('runtime value');
	});

	test('reads public variables at runtime and at build time', async ({ page }) => {
		await page.goto('/env');
		await expect(page.getByTestId('dynamic')).toHaveText('Runtime name');
		await expect(page.getByTestId('static')).toHaveText('static');
		await hydrated(page);
		await expect(page.getByTestId('browser')).toHaveText('true');
	});
});

test.describe('service worker', () => {
	test('registers, caches the build and serves visited pages offline', async ({ page, context }) => {
		await page.goto('/about');
		await hydrated(page);
		await page.waitForFunction(async () => (await navigator.serviceWorker.ready).active?.state === 'activated');
		await page.reload();
		await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
		await page.reload();
		await context.setOffline(true);
		await page.reload();
		await expect(page.getByTestId('about')).toBeVisible();
		await context.setOffline(false);
	});

	test('is served with Service-Worker-Allowed', async ({ request }) => {
		const res = await request.get('/service-worker.js');
		expect(res.status()).toBe(200);
		expect(res.headers()['service-worker-allowed']).toBe('/');
		expect(await res.text()).toContain('cache-');
	});
});

test.describe('async components', () => {
	test('await in a component resolves before the server sends the HTML', async ({ request, page }) => {
		const html = await (await request.get('/async')).text();
		expect(html).toContain('data-testid="async-ssr">true');
		await page.goto('/async');
		await hydrated(page);
		await page.getByTestId('async-count').click();
		await expect(page.getByTestId('async-count')).toHaveText('2 doubled is 4');
	});

	test('async components also render on client-side navigation', async ({ page }) => {
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: /Async components/ }).click();
		await expect(page.getByTestId('async-ssr')).toHaveText('false');
	});
});
