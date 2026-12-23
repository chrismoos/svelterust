import { expect, test } from '@playwright/test';
import { hydrated } from './helpers';

test.describe('loading data', () => {
	test('universal loads fetch in-process on the server and hydrate without refetching', async ({ page }) => {
		const apiCalls: string[] = [];
		page.on('request', (r) => r.url().includes('/api/time') && apiCalls.push(r.url()));
		await page.goto('/universal');
		await hydrated(page);
		await expect(page.getByTestId('from-ssr')).toHaveText('true');
		await expect(page.getByTestId('loaded-in')).toHaveText('browser');
		expect(apiCalls).toEqual([]);

		const before = await page.getByTestId('now').textContent();
		await page.getByTestId('invalidate').click();
		await expect(page.getByTestId('from-ssr')).toHaveText('false');
		await expect(page.getByTestId('now')).not.toHaveText(before!);
		expect(apiCalls).toHaveLength(1);
	});

	test('setHeaders from a universal load reaches the response', async ({ request }) => {
		const res = await request.get('/universal');
		expect(res.headers()['cache-control']).toBe('private, max-age=0');
	});

	test('invalidate() reruns a Rust load that declared the dependency', async ({ page }) => {
		await page.goto('/todos');
		await hydrated(page);
		await page.request.post('/api/todos', { data: { text: 'Added behind your back' } });
		await expect(page.getByTestId('todos')).not.toContainText('Added behind your back');
		await page.getByTestId('refresh').click();
		await expect(page.getByTestId('todos')).toContainText('Added behind your back');
	});

	test('Parent<T> reads the layout data in Rust', async ({ page }) => {
		await page.goto('/parent/child');
		await expect(page.getByTestId('parent-result')).toHaveText("The child computed 42 from its parent's multiplier of 3.");
	});

	test('__data.json returns server data with what each load used', async ({ request }) => {
		const res = await request.get('/blog/hello-world/__data.json');
		const body = await res.json();
		expect(body.type).toBe('data');
		const page = body.nodes[body.nodes.length - 1];
		expect(page.type).toBe('data');
		expect(page.data.post.slug).toBe('hello-world');
		expect(page.uses.params).toEqual(['slug']);
		const skipped = await (await request.get('/todos/__data.json?x-sveltekit-invalidated=001')).json();
		expect(skipped.nodes[0]).toEqual({ type: 'skip' });
		expect(skipped.nodes[1]).toBeNull();
		expect(skipped.nodes[2].type).toBe('data');
	});
});

test.describe('endpoints', () => {
	test('GET and POST handlers in +server.rs', async ({ request }) => {
		const created = await request.post('/api/todos', { data: { text: 'From the API' } });
		expect(created.status()).toBe(201);
		expect((await created.json()).text).toBe('From the API');
		const list = await (await request.get('/api/todos')).json();
		expect(list.map((t: { text: string }) => t.text)).toContain('From the API');
		const bad = await request.post('/api/todos', { data: { text: ' ' } });
		expect(bad.status()).toBe(400);
		expect((await bad.json()).message).toBe('text is required');
	});

	test('request_event() reaches code the handler calls', async ({ request }) => {
		expect(await (await request.get('/api/whoami')).json()).toEqual({ name: null, route: '/api/whoami' });
	});

	test('read() returns build files by URL, and nothing outside the build', async ({ request }) => {
		expect(await (await request.get('/api/read?url=' + encodeURIComponent('./robots.txt'))).text()).toContain('User-agent');
		expect((await request.get('/api/read?url=' + encodeURIComponent('/../Cargo.toml'))).status()).toBe(404);
		expect((await request.get('/api/read?url=' + encodeURIComponent('/manifest.json'))).status()).toBe(404);
	});

	test('a fallback handler answers any method', async ({ request }) => {
		const res = await request.put('/api/echo', { data: 'payload' });
		expect(await res.text()).toBe('PUT payload');
	});
});

test.describe('streaming', () => {
	test('streamed values arrive after the page, on the same response', async ({ page, request }) => {
		const html = await (await request.get('/stream')).text();
		expect(html).toContain('Loading comments…');
		expect(html).toContain('__svelterust.resolve(');
		expect(html.indexOf('Worth the wait.')).toBeGreaterThan(html.indexOf('</div>'));

		await page.goto('/stream');
		await expect(page.getByTestId('comments')).toContainText('Ferris: Worth the wait.');
		await expect(page.getByTestId('flaky-error')).toHaveText('The flaky service is down');
	});

	test('streamed values also work on client-side navigation', async ({ page }) => {
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: 'Streamed load data' }).click();
		await expect(page.getByTestId('comments-pending')).toBeVisible();
		await expect(page.getByTestId('comments')).toContainText('Svelte: Still rendering on the server.');
		await expect(page.getByTestId('flaky-error')).toHaveText('The flaky service is down');
	});

	test('__data.json streams as newline-delimited JSON', async ({ request }) => {
		const res = await request.get('/stream/__data.json');
		expect(res.headers()['content-type']).toBe('text/sveltekit-data');
		const lines = (await res.text()).trim().split('\n').map((l) => JSON.parse(l));
		expect(lines[0].type).toBe('data');
		const chunks = lines.slice(1);
		expect(chunks).toHaveLength(2);
		expect(chunks.find((c) => c.error)?.status).toBe(503);
		expect(chunks.find((c) => c.data)?.data[0].author).toBe('Ferris');
	});
});

test.describe('transport', () => {
	test('Rust values decode into class instances on the server and in the browser', async ({ page, request }) => {
		const html = await (await request.get('/transport')).text();
		expect(html).toContain("Length of the load's vector: 5");
		expect(html).toContain("Length of the remote query's vector: 10");
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: /transport/ }).click();
		await expect(page.getByTestId('length')).toHaveText("Length of the load's vector: 5");
		await expect(page.getByTestId('remote-length')).toHaveText("Length of the remote query's vector: 10");
	});
});
