import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('form actions', () => {
	test('use:enhance submits without reloading and refreshes the data', async ({ page }) => {
		await page.goto('/todos');
		await hydrated(page);
		await mark(page);
		await page.getByPlaceholder('What needs doing?').fill('Enhanced todo');
		await page.getByRole('button', { name: 'Add', exact: true }).click();
		await expect(page.getByTestId('created')).toHaveText('Added “Enhanced todo”.');
		await expect(page.getByTestId('todos')).toContainText('Enhanced todo');
		await expect(page.getByPlaceholder('What needs doing?')).toHaveValue('');
		expect(await marked(page)).toBe(true);
	});

	test('fail() returns typed data and the form keeps the input', async ({ page }) => {
		await page.goto('/todos');
		await hydrated(page);
		await page.getByPlaceholder('What needs doing?').fill('x'.repeat(100));
		await page.getByRole('button', { name: 'Add', exact: true }).click();
		await expect(page.getByTestId('form-error')).toHaveText('That is too long.');
	});

	test('named actions toggle and delete', async ({ page }) => {
		await page.goto('/todos');
		await hydrated(page);
		await page.getByPlaceholder('What needs doing?').fill('Short-lived');
		await page.getByRole('button', { name: 'Add', exact: true }).click();
		const item = page.getByTestId('todos').locator('li', { hasText: 'Short-lived' });
		await item.getByRole('button', { name: 'toggle Short-lived' }).click();
		await expect(item).toHaveClass(/done/);
		await item.getByRole('button', { name: 'delete Short-lived' }).click();
		await expect(page.getByTestId('todos')).not.toContainText('Short-lived');
	});

	test('the same forms work without JavaScript', async ({ browser }) => {
		const context = await browser.newContext({ javaScriptEnabled: false });
		const page = await context.newPage();
		await page.goto('/todos');
		await page.getByPlaceholder('What needs doing?').fill('Plain post');
		await page.getByRole('button', { name: 'Add', exact: true }).click();
		await expect(page.getByTestId('created')).toHaveText('Added “Plain post”.');
		await expect(page.getByTestId('todos')).toContainText('Plain post');

		await page.getByRole('button', { name: 'Add', exact: true }).click();
		await expect(page.getByTestId('form-error')).toHaveText('Enter some text.');
		await context.close();
	});

	test('a failed plain post responds with the failure status', async ({ request, baseURL }) => {
		const res = await request.post('/todos?/create', {
			form: { text: '' },
			headers: { accept: 'text/html', origin: new URL(baseURL!).origin }
		});
		expect(res.status()).toBe(400);
		expect(await res.text()).toContain('Enter some text.');
	});

	test('enhanced posts get JSON action results', async ({ request, baseURL }) => {
		const origin = new URL(baseURL!).origin;
		const ok = await request.post('/todos?/create', {
			form: { text: 'Via JSON' },
			headers: { accept: 'application/json', 'x-sveltekit-action': 'true', origin }
		});
		const body = await ok.json();
		expect(body.type).toBe('success');
		expect(body.data.created.text).toBe('Via JSON');

		const missing = await request.post('/todos?/nope', {
			form: {},
			headers: { accept: 'application/json', 'x-sveltekit-action': 'true', origin }
		});
		expect(missing.status()).toBe(404);
		expect((await missing.json()).error.message).toBe("No action with name 'nope' found");
	});

	test('cross-site form posts are rejected', async ({ request }) => {
		const res = await request.post('/todos?/create', {
			form: { text: 'csrf' },
			headers: { origin: 'https://evil.example', accept: 'text/html' }
		});
		expect(res.status()).toBe(403);
	});

	test('file uploads reach a Multipart action', async ({ page }) => {
		await page.goto('/upload');
		await hydrated(page);
		await page.getByTestId('file').setInputFiles({ name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('hello upload') });
		await page.getByRole('button', { name: 'Upload' }).click();
		await expect(page.getByTestId('upload-result')).toHaveText('Received notes.txt, 12 bytes.');
		await page.getByRole('button', { name: 'Upload' }).click();
		await expect(page.getByTestId('upload-error')).toHaveText('Choose a file first');
	});
});

test.describe('cookies and hooks', () => {
	test('signing in sets a cookie the handle hook reads', async ({ page }) => {
		await page.goto('/account');
		await expect(page).toHaveURL(/\/login$/);
		await hydrated(page);
		await page.getByLabel('Name').fill('Ada');
		await page.getByLabel('Password').fill('wrong');
		await page.getByRole('button', { name: 'Sign in' }).click();
		await expect(page.getByTestId('login-error')).toBeVisible();
		await expect(page.getByLabel('Name')).toHaveValue('Ada');

		await page.getByLabel('Password').fill('hunter2');
		await page.getByRole('button', { name: 'Sign in' }).click();
		await expect(page).toHaveURL(/\/account$/);
		await expect(page.getByTestId('account-name')).toHaveText('Hello, Ada.');
		await expect(page.getByTestId('user')).toHaveText('Signed in as Ada');

		const cookies = await page.context().cookies();
		const session = cookies.find((c) => c.name === 'session');
		expect(session?.httpOnly).toBe(true);
		expect(session?.sameSite).toBe('Lax');

		await page.getByTestId('logout').click();
		await expect(page).toHaveURL(/\/$/);
		await expect(page.getByTestId('user')).toHaveText('Not signed in');
	});
});
