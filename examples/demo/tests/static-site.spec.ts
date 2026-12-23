import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('static adapter', () => {
	test('prerendered pages are files and hydrate', async ({ page, request }) => {
		const html = await (await request.get('/about')).text();
		expect(html).toContain('data-testid="building">cargo run -- prerender');
		await page.goto('/about');
		await hydrated(page);
		await expect(page.getByTestId('about')).toBeVisible();
	});

	test('client navigation between prerendered pages reads the exported data files', async ({ page }) => {
		await page.goto('/blog/hello-world');
		await hydrated(page);
		await mark(page);
		await page.getByRole('link', { name: 'One binary' }).click();
		await expect(page.getByTestId('post-title')).toHaveText('One binary');
		expect(await marked(page)).toBe(true);
	});

	test('the fallback page starts the app for paths that were not exported', async ({ page }) => {
		let loads = 0;
		page.on('load', () => loads++);
		await page.goto('/shallow');
		await page.waitForFunction(() => (window as any).__svelterust_started === true);
		// The root layout has a server load, so without a server the router shows the error page.
		await expect(page.getByTestId('error-status')).toBeVisible();
		await page.waitForTimeout(500);
		expect(loads).toBe(1);
	});
});
