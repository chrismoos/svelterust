import { expect, test, type Page } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

const REMOTE = '/_app/remote/routes/remote-ts/notes';

function remote_requests(page: Page) {
	const urls: string[] = [];
	page.on('request', (r) => r.url().includes(REMOTE) && urls.push(r.url()));
	return urls;
}

test.describe('remote functions in TypeScript', () => {
	test('queries, a batch and a prerender render on the server and hydrate without requests', async ({ page }) => {
		const calls = remote_requests(page);
		await page.goto('/remote-ts');
		await hydrated(page);
		await expect(page.getByTestId('limits')).toHaveText('Up to 60 characters.');
		await expect(page.getByTestId('first-note')).toHaveText('First: Try remote functions in TypeScript');
		await expect(page.getByTestId('meta-1')).toHaveText('priority 1, pinned');
		expect(calls).toEqual([]);
	});

	test('a form validates typed fields with its schema and refreshes the query in one response', async ({ page }) => {
		const text = `typed ${Date.now()}`;
		await page.goto('/remote-ts');
		await hydrated(page);
		await mark(page);
		const form = page.getByTestId('note-form');

		await form.getByRole('button', { name: 'Add' }).click();
		await expect(page.getByTestId('text-issue')).toHaveText('Write something first.');
		await expect(page.getByTestId('priority-issue')).toHaveText('Pick a priority.');

		const calls = remote_requests(page);
		await form.getByLabel('Text').fill(`  ${text}  `);
		await form.getByLabel('Priority').fill('4');
		await form.getByLabel('Pinned').check();
		await form.getByLabel('work').check();
		await form.getByLabel('home').check();
		await form.getByRole('button', { name: 'Add' }).click();

		await expect(page.getByTestId('note-added')).toContainText(`: ${text}`);
		const item = page.getByTestId('notes').locator('li', { hasText: text });
		await expect(item.locator('small')).toHaveText('priority 4, pinned, work home');
		await expect(page.getByTestId('text-issue')).toHaveCount(0);
		expect(calls.map((u) => new URL(u).pathname)).toEqual([`${REMOTE}/addNote`]);
		expect(await marked(page)).toBe(true);
	});

	test('invalid() in the handler reports an issue on its field', async ({ page }) => {
		await page.goto('/remote-ts');
		await hydrated(page);
		const form = page.getByTestId('note-form');
		await form.getByLabel('Text').fill('spam');
		await form.getByLabel('Priority').fill('2');
		await form.getByRole('button', { name: 'Add' }).click();
		await expect(page.getByTestId('text-issue')).toHaveText('That looks like spam.');
		await expect(form.getByLabel('Text')).toHaveAttribute('aria-invalid', 'true');
	});

	test('the same form works without JavaScript', async ({ browser }) => {
		const text = `no-js ${Date.now()}`;
		const context = await browser.newContext({ javaScriptEnabled: false });
		const page = await context.newPage();
		await page.goto('/remote-ts');
		const form = page.getByTestId('note-form');

		await form.getByLabel('Text').fill(text);
		await form.getByRole('button', { name: 'Add' }).click();
		await expect(page.getByTestId('priority-issue')).toHaveText('Pick a priority.');
		await expect(form.getByLabel('Text')).toHaveValue(text);

		await form.getByLabel('Priority').fill('5');
		await form.getByLabel('home').check();
		await form.getByRole('button', { name: 'Add' }).click();
		await expect(page.getByTestId('note-added')).toContainText(`: ${text}`);
		await expect(page.getByTestId('notes').locator('li', { hasText: text }).locator('small')).toHaveText(
			'priority 5, home'
		);
		await context.close();
	});

	test('a command changes Rust state and the query it refreshed updates without a request', async ({ page }) => {
		await page.goto('/remote-ts');
		await hydrated(page);
		const before = await page.getByTestId('toggle-1').textContent();
		const after = before === 'Done' ? 'Undo' : 'Done';
		const calls = remote_requests(page);
		await page.getByTestId('toggle-1').click();
		await expect(page.getByTestId('toggle-1')).toHaveText(after);
		expect(calls.map((u) => new URL(u).pathname)).toEqual([`${REMOTE}/toggleNote`]);
		await page.reload();
		await expect(page.getByTestId('toggle-1')).toHaveText(after);
	});

	test('cookies set by a command persist and the refreshed query reads them', async ({ page }) => {
		await page.goto('/remote-ts');
		await hydrated(page);
		const before = Number(await page.getByTestId('visits').textContent());
		await page.getByTestId('visit').click();
		await expect(page.getByTestId('visits')).toHaveText(String(before + 1));
		await page.reload();
		await expect(page.getByTestId('visits')).toHaveText(String(before + 1));
	});

	test('the endpoints speak the same JSON as Rust remote functions', async ({ request, baseURL }) => {
		const batch = await request.get(`${REMOTE}/noteText?payload=${encodeURIComponent('[1,999]')}`);
		expect(await batch.json()).toEqual({ type: 'result', result: ['Try remote functions in TypeScript', null] });

		const not_array = await request.get(`${REMOTE}/noteText?payload=${encodeURIComponent('1')}`);
		expect(not_array.status()).toBe(400);

		const bad_arg = await request.post(`${REMOTE}/toggleNote`, {
			data: { payload: 'one' },
			headers: { origin: baseURL! }
		});
		expect(bad_arg.status()).toBe(400);
		expect((await bad_arg.json()).error.message).toBe('Invalid argument');

		const missing = await request.post(`${REMOTE}/toggleNote`, {
			data: { payload: 999 },
			headers: { origin: baseURL! }
		});
		expect(missing.status()).toBe(500);
		expect((await missing.json()).error.message).toBe('Something went wrong on our side');

		const wrong_method = await request.get(`${REMOTE}/toggleNote`);
		expect(wrong_method.status()).toBe(405);
		expect(wrong_method.headers()['allow']).toBe('POST');

		const cross_site = await request.post(`${REMOTE}/toggleNote`, {
			data: { payload: 1 },
			headers: { origin: 'https://elsewhere.example' }
		});
		expect(cross_site.status()).toBe(403);
	});
});
