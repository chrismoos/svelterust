import { expect, test } from '@playwright/test';
import { hydrated } from './helpers';

test.describe('routing', () => {
	test('parameter matchers pick the right route', async ({ page }) => {
		await page.goto('/items/42');
		await expect(page.getByTestId('item')).toHaveText('Item #42');
		await page.goto('/items/forty-two');
		await expect(page.getByTestId('item-slug')).toHaveText('Not a number: forty-two');
	});

	test('matchers also run on client-side navigation', async ({ page }) => {
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: 'its fallback' }).click();
		await expect(page.getByTestId('item-slug')).toHaveText('Not a number: forty-two');
		await page.goBack();
		await page.getByRole('link', { name: 'Parameter matcher' }).click();
		await expect(page.getByTestId('item')).toHaveText('Item #42');
	});

	test('rest and optional parameters', async ({ page }) => {
		await page.goto('/files/docs/guide/intro.md');
		await expect(page.getByTestId('path')).toHaveText('docs/guide/intro.md');
		await page.goto('/lang');
		await expect(page.getByTestId('greeting')).toHaveText('Hello');
		await hydrated(page);
		await page.getByRole('link', { name: 'fr' }).click();
		await expect(page.getByTestId('greeting')).toHaveText('Bonjour');
	});

	test('route groups add a layout without changing the URL, resets skip it', async ({ page }) => {
		await page.goto('/pricing');
		await expect(page.getByTestId('pricing')).toBeVisible();
		await expect(page.getByTestId('marketing-banner')).toBeVisible();
		await page.goto('/landing');
		await expect(page.getByTestId('landing')).toBeVisible();
		await expect(page.getByTestId('marketing-banner')).toHaveCount(0);
		await expect(page.getByTestId('user')).toBeVisible();
	});

	test('the reroute hook maps translated URLs', async ({ page }) => {
		await page.goto('/de/ueber-uns');
		await expect(page.getByTestId('about')).toBeVisible();
		await expect(page.getByTestId('about-url')).toHaveText('/de/ueber-uns');
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: /Rerouted URL/ }).click();
		await expect(page.getByTestId('about')).toBeVisible();
		await expect(page).toHaveURL(/\/de\/ueber-uns$/);
	});
});

test.describe('errors and redirects', () => {
	test('error() in a Rust load renders the nearest +error.svelte inside its layouts', async ({ page }) => {
		const res = await page.goto('/blog/missing');
		expect(res?.status()).toBe(404);
		await expect(page.getByTestId('blog-error')).toHaveText('No luck: 404');
		await expect(page.getByTestId('post-list')).toBeVisible();
	});

	test('the same error page renders on client-side navigation', async ({ page }) => {
		await page.goto('/blog');
		await hydrated(page);
		await page.getByRole('link', { name: 'A post that does not exist' }).click();
		await expect(page.getByTestId('blog-error')).toHaveText('No luck: 404');
	});

	test('expected errors keep their status and message', async ({ page }) => {
		const res = await page.goto('/errors/expected');
		expect(res?.status()).toBe(418);
		await expect(page.getByTestId('error-message')).toHaveText("I'm a teapot");
	});

	test('unexpected errors go through handle_error and hide the details', async ({ page }) => {
		const res = await page.goto('/errors/unexpected');
		expect(res?.status()).toBe(500);
		await expect(page.getByTestId('error-message')).toHaveText('Something went wrong on our side');
		await expect(page.getByTestId('error-id')).toContainText('Reference: E');
		expect(await page.content()).not.toContain('does/not/exist');
	});

	test('error() in a universal load', async ({ page }) => {
		const res = await page.goto('/errors/universal');
		expect(res?.status()).toBe(400);
		await expect(page.getByTestId('error-message')).toHaveText('The universal load refused');
	});

	test('unknown URLs render the root error page with a 404', async ({ page }) => {
		const res = await page.goto('/does/not/exist');
		expect(res?.status()).toBe(404);
		await expect(page.getByTestId('error-status')).toHaveText('404');
		await expect(page.getByTestId('error-message')).toHaveText('Not Found: /does/not/exist');
	});

	test('redirects from Rust and universal loads, on the server and the client', async ({ page }) => {
		await page.goto('/redirects/server');
		await expect(page).toHaveURL(/\/about\?from=server$/);
		await page.goto('/redirects/universal');
		await expect(page).toHaveURL(/\/about\?from=universal$/);
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: 'Redirect from a Rust load' }).click();
		await expect(page).toHaveURL(/\/about\?from=server$/);
		await page.goto('/features');
		await hydrated(page);
		await page.getByRole('link', { name: 'from a universal load' }).click();
		await expect(page).toHaveURL(/\/about\?from=universal$/);
	});
});
