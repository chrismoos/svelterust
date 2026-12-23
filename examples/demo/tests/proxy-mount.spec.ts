import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('relative paths behind a mounting proxy', () => {
	test('pages, assets, navigation and remote calls stay under the mount', async ({ page }) => {
		const outside: string[] = [];
		page.on('response', (r) => {
			if (new URL(r.url()).pathname.startsWith('/mounted') === false) outside.push(r.url());
		});
		await page.goto('/mounted/');
		await hydrated(page);
		await expect.poll(() => page.getByTestId('logo').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
		await page.getByTestId('counter').click();
		await expect(page.getByTestId('counter')).toHaveText('Clicked 1 times');
		await mark(page);

		await page.getByRole('link', { name: 'Blog' }).click();
		await expect(page).toHaveURL(/\/mounted\/blog$/);
		await page.getByRole('link', { name: 'One binary' }).click();
		await expect(page.getByTestId('post-title')).toHaveText('One binary');
		await page.getByRole('link', { name: 'Universal load' }).click();
		await expect(page.getByTestId('loaded-in')).toHaveText('browser');
		expect(await marked(page)).toBe(true);

		await page.goto('/mounted/remote');
		await hydrated(page);
		const before = Number(await page.getByTestId('likes').textContent());
		await page.getByTestId('like').click();
		await expect(page.getByTestId('likes')).toHaveText(String(before + 1));

		expect(outside).toEqual([]);
	});

	test('deep pages link their assets relative to themselves', async ({ request }) => {
		const html = await (await request.get('/mounted/blog/hello-world')).text();
		expect(html).toMatch(/href="\.\.\/_app\/immutable\/entry\/start\.[\w-]+\.js"/);
		expect(html).toContain('href="../favicon.svg"');
	});
});
