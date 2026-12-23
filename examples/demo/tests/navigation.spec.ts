import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('client-side navigation', () => {
	test('follows links without reloading and keeps shared layouts mounted', async ({ page }) => {
		await page.goto('/blog/hello-world');
		await hydrated(page);
		await mark(page);
		const layoutRequests: string[] = [];
		page.on('request', (r) => r.url().includes('__data.json') && layoutRequests.push(r.url()));
		await page.getByRole('link', { name: 'One binary' }).click();
		await expect(page.getByTestId('post-title')).toHaveText('One binary');
		expect(await marked(page)).toBe(true);
		expect(layoutRequests).toHaveLength(1);
		expect(layoutRequests[0]).toMatch(/\/blog\/one-binary\/__data\.json\?x-sveltekit-invalidated=0+1$/);
	});

	test('goes back and forward through history', async ({ page }) => {
		await page.goto('/');
		await hydrated(page);
		await mark(page);
		await page.getByRole('link', { name: 'Blog' }).click();
		await expect(page).toHaveURL(/\/blog$/);
		await page.getByRole('link', { name: 'Hello, world' }).click();
		await expect(page.getByTestId('post-title')).toHaveText('Hello, world');
		await page.goBack();
		await expect(page).toHaveURL(/\/blog$/);
		await page.goBack();
		await expect(page.getByTestId('greeting')).toBeVisible();
		await page.goForward();
		await expect(page).toHaveURL(/\/blog$/);
		expect(await marked(page)).toBe(true);
	});

	test('restores the scroll position on back', async ({ page }) => {
		await page.setViewportSize({ width: 800, height: 300 });
		await page.goto('/features');
		await hydrated(page);
		await page.evaluate(() => window.scrollTo(0, 200));
		await page.getByRole('link', { name: 'Snapshots' }).click();
		await expect(page.getByTestId('draft')).toBeVisible();
		expect(await page.evaluate(() => scrollY)).toBe(0);
		await page.goBack();
		await expect(page.getByRole('link', { name: 'Snapshots' })).toBeVisible();
		await expect.poll(() => page.evaluate(() => scrollY)).toBe(200);
	});

	test('goto and preloadData work from code', async ({ page }) => {
		await page.goto('/navigation');
		await hydrated(page);
		await page.getByTestId('preload').click();
		await expect(page.getByTestId('preloaded')).toHaveText('One binary');
		await mark(page);
		await page.getByTestId('goto').click();
		await expect(page.getByTestId('post-title')).toHaveText('Hello, world');
		expect(await marked(page)).toBe(true);
	});

	test('beforeNavigate can cancel and afterNavigate reports arrivals', async ({ page }) => {
		await page.goto('/navigation');
		await hydrated(page);
		await expect(page.getByTestId('arrivals')).toContainText('enter from nowhere');
		await page.getByTestId('dirty').check();
		await page.getByTestId('leave').click();
		await expect(page.getByTestId('blocked')).toHaveText('Blocked navigations: 1');
		await expect(page).toHaveURL(/\/navigation$/);
		await page.getByTestId('dirty').uncheck();
		await page.getByTestId('leave').click();
		await expect(page.getByTestId('about')).toBeVisible();
	});

	test('data-sveltekit-reload makes a full page load', async ({ page }) => {
		await page.goto('/navigation');
		await hydrated(page);
		await mark(page);
		await page.getByTestId('reload-link').click();
		await expect(page.getByTestId('about')).toBeVisible();
		expect(await marked(page)).toBe(false);
	});

	test('reports navigation progress through $app/state', async ({ page }) => {
		await page.goto('/');
		await hydrated(page);
		await page.route('**/todos/__data.json*', async (route) => {
			await new Promise((r) => setTimeout(r, 400));
			await route.continue();
		});
		await page.getByRole('link', { name: 'Todos' }).click();
		await expect(page.getByTestId('navigating')).toHaveText('loading /todos');
		await expect(page.getByTestId('navigating')).toHaveText('idle');
		await expect(page.getByRole('heading', { name: 'Todos' })).toBeVisible();
	});

	test('pushState opens a shallow route that back closes', async ({ page }) => {
		await page.goto('/shallow');
		await hydrated(page);
		await page.getByRole('link', { name: 'Coast' }).click();
		await expect(page.getByTestId('modal')).toContainText('Coast');
		await expect(page).toHaveURL(/photo=Coast/);
		await page.goBack();
		await expect(page.getByTestId('modal')).toBeHidden();
	});

	test('snapshots restore component state on back', async ({ page }) => {
		await page.goto('/snapshot');
		await hydrated(page);
		await page.getByTestId('draft').fill('half-written thought');
		await page.getByRole('link', { name: 'Go somewhere else' }).click();
		await expect(page.getByTestId('about')).toBeVisible();
		await page.goBack();
		await expect(page.getByTestId('draft')).toHaveValue('half-written thought');
	});

	test('unknown routes fall back to a full page load', async ({ page }) => {
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: 'Unknown route' }).click();
		await expect(page.getByTestId('error-status')).toHaveText('404');
	});

	test('a page that throws while rendering shows the error page, not the old page', async ({ page }) => {
		await page.goto('/render-error');
		await hydrated(page);
		await page.getByTestId('to-boom').click();
		await expect(page).toHaveURL(/\/render-error\/boom$/);
		await expect(page.getByTestId('error-status')).toHaveText('500');
		await expect(page.getByTestId('boom')).toBeHidden();
		await expect(page.getByTestId('to-boom')).toBeHidden();
	});
});
