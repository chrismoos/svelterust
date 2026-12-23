import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('remote functions', () => {
	test('queries render on the server and hydrate without another request', async ({ page }) => {
		const remoteCalls: string[] = [];
		page.on('request', (r) => r.url().includes('/_app/remote/') && remoteCalls.push(r.url()));
		await page.goto('/remote');
		await hydrated(page);
		await expect(page.getByTestId('rules')).toContainText('Be kind.');
		expect(remoteCalls).toEqual([]);
	});

	test('batched queries send the calls of one tick as one request', async ({ page }) => {
		const batches: string[] = [];
		page.on('request', (r) => r.url().includes('/_app/remote/lib/likes/likes_of') && batches.push(r.url()));
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: /Remote functions/ }).click();
		await expect(page.getByTestId('batched')).toContainText('alpha: 0');
		await expect(page.getByTestId('batched')).toContainText('beta: 0');
		expect(batches).toHaveLength(1);
		const payload = JSON.parse(new URL(batches[0]).searchParams.get('payload')!);
		expect(payload).toEqual(['alpha', 'beta', 'remote-page']);
	});

	test('batched queries render on the server too', async ({ request }) => {
		const html = await (await request.get('/remote')).text();
		expect(html).toContain('alpha: 0');
		const bad = await request.get('/_app/remote/lib/likes/likes_of?payload=' + encodeURIComponent('"one"'));
		expect(bad.status()).toBe(400);
	});

	test('a command updates the query it names', async ({ page }) => {
		await page.goto('/remote');
		await hydrated(page);
		const before = Number(await page.getByTestId('likes').textContent());
		await page.getByTestId('like').click();
		await expect(page.getByTestId('likes')).toHaveText(String(before + 1));
	});

	test('a remote form submits with fetch, refreshes queries and reports failures', async ({ page }) => {
		await page.goto('/remote');
		await hydrated(page);
		await mark(page);
		const form = page.getByTestId('sign-form');
		await form.getByRole('button', { name: 'Sign' }).click();
		await expect(page.getByTestId('name-issue')).toHaveText('Enter your name.');
		await expect(page.getByTestId('message-issue')).toHaveText('Write a message.');
		await expect(form.getByLabel('Name')).toHaveAttribute('aria-invalid', 'true');
		await form.getByLabel('Name').fill('Grace');
		await form.getByLabel('Message').fill('Lovely binary.');
		await form.getByRole('button', { name: 'Sign' }).click();
		await expect(page.getByTestId('sign-result')).toHaveText('Thanks, Grace.');
		await expect(page.getByTestId('entries')).toContainText('Grace: Lovely binary.');
		await expect(page.getByTestId('name-issue')).toHaveCount(0);
		expect(await marked(page)).toBe(true);
	});

	test('preflight checks values in the browser before sending them', async ({ page }) => {
		await page.goto('/remote');
		await hydrated(page);
		const posts: string[] = [];
		page.on('request', (r) => r.method() === 'POST' && posts.push(r.url()));
		const form = page.getByTestId('sign-form');
		await form.getByLabel('Name').fill('Grace');
		await form.getByLabel('Message').fill('x'.repeat(141));
		await form.getByRole('button', { name: 'Sign' }).click();
		await expect(page.getByTestId('message-issue')).toHaveText('Too long, checked before sending.');
		expect(posts).toEqual([]);
	});

	test('buttonProps sends a form to another remote form', async ({ page }) => {
		await page.goto('/remote');
		await hydrated(page);
		await page.getByTestId('sign-form').getByLabel('Message').fill('quiet words');
		await page.getByTestId('preview').click();
		await expect(page.getByTestId('preview-result')).toHaveText('QUIET WORDS');
		await expect(page.getByTestId('entries')).not.toContainText('quiet words');
	});

	test('form.for keeps a separate state per instance', async ({ page }) => {
		await page.goto('/remote');
		await hydrated(page);
		const form = page.getByTestId('sign-form');
		for (const name of ['One', 'Two']) {
			await form.getByLabel('Name').fill(name);
			await form.getByLabel('Message').fill(`entry ${name}`);
			await form.getByRole('button', { name: 'Sign' }).click();
			await expect(page.getByTestId('entries')).toContainText(`entry ${name}`);
		}
		await page.getByTestId('flag-1').click();
		await expect(page.getByTestId('flag-1')).toHaveText('Flagged');
		await expect(page.getByTestId('flag-0')).toHaveText('Flag');
	});

	test('the same remote form works without JavaScript', async ({ browser }) => {
		const context = await browser.newContext({ javaScriptEnabled: false });
		const page = await context.newPage();
		await page.goto('/remote');
		const form = page.getByTestId('sign-form');
		await form.getByLabel('Name').fill('Ada');
		await form.getByLabel('Message').fill('No scripts needed.');
		await form.getByRole('button', { name: 'Sign' }).click();
		await expect(page.getByTestId('sign-result')).toHaveText('Thanks, Ada.');
		await expect(page.getByTestId('entries')).toContainText('Ada: No scripts needed.');
		await form.getByLabel('Name').fill('Ada');
		await form.getByRole('button', { name: 'Sign' }).click();
		await expect(page.getByTestId('message-issue')).toHaveText('Write a message.');
		await expect(form.getByLabel('Name')).toHaveValue('Ada');
		await form.getByLabel('Message').fill('Previewed without scripts');
		await page.getByTestId('preview').click();
		await expect(page.getByTestId('preview-result')).toHaveText('PREVIEWED WITHOUT SCRIPTS');
		await context.close();
	});

	test('a Standard Schema validates and transforms arguments on the server', async ({ page, request, baseURL }) => {
		await page.goto('/remote');
		await expect(page.getByTestId('shout')).toHaveText('HELLO!');
		const bad = await request.get('/_app/remote/routes/remote/data/shout?payload=' + encodeURIComponent('"   "'));
		expect(bad.status()).toBe(400);
		const body = await bad.json();
		expect(body.error.issues[0].message).toBe('Say something.');
		const posted = await request.post('/_app/remote/routes/remote/data/sign', {
			form: { name: '  Spaces  ', message: '   ' },
			headers: { accept: 'application/json', origin: new URL(baseURL!).origin }
		});
		const result = (await posted.json()).result;
		expect(result.type).toBe('invalid');
		expect(result.issues).toEqual([{ message: 'Write a message.', path: ['message'] }]);
	});

	test('the remote endpoints speak JSON', async ({ request }) => {
		const q = await request.get('/_app/remote/lib/likes/likes?payload=' + encodeURIComponent(JSON.stringify('api')));
		expect(await q.json()).toEqual({ type: 'result', result: 0 });
		const c = await request.post('/_app/remote/lib/likes/like', { data: { payload: 'api' } });
		expect(await c.json()).toEqual({ type: 'result', result: 1 });
		const bad = await request.post('/_app/remote/lib/likes/like', { data: { payload: '' } });
		expect(bad.status()).toBe(400);
		expect((await bad.json()).error.message).toBe('Nothing to like');
		const wrong_method = await request.get('/_app/remote/lib/likes/like');
		expect(wrong_method.status()).toBe(405);
		const missing = await request.get('/_app/remote/lib/likes/nope');
		expect(missing.status()).toBe(404);
	});
});
