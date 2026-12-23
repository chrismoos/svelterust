import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('paths.base', () => {
	test('serves pages, data and assets under the base path only', async ({ request }) => {
		const html = await (await request.get('/app/', { headers: { accept: 'text/html' } })).text();
		expect(html).toMatch(/href="\.\/_app\/immutable\/entry\/start\.[\w-]+\.js"/);
		expect(html).toContain('href="./favicon.svg"');
		const deep = await (await request.get('/app/blog/hello-world')).text();
		expect(deep).toContain('href="../favicon.svg"');
		expect((await request.get('/app/blog/hello-world/__data.json')).status()).toBe(200);
		expect((await request.get('/app/robots.txt')).status()).toBe(200);
		expect((await request.get('/blog/hello-world')).status()).toBe(404);
	});

	test('the client router navigates under the base path', async ({ page }) => {
		await page.goto('/app/');
		await hydrated(page);
		await page.getByTestId('counter').click();
		await expect(page.getByTestId('counter')).toHaveText('Clicked 1 times');
		await mark(page);
		await page.getByRole('link', { name: 'Todos' }).click();
		await expect(page).toHaveURL(/\/app\/todos$/);
		await expect(page.getByRole('heading', { name: 'Todos' })).toBeVisible();
		await page.getByRole('link', { name: 'Blog' }).click();
		await page.getByRole('link', { name: 'Hello, world' }).click();
		await expect(page.getByTestId('post-title')).toHaveText('Hello, world');
		expect(await marked(page)).toBe(true);
	});
});
