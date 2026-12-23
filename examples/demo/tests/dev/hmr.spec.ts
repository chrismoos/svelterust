import fs from 'node:fs';
import { expect, test } from '@playwright/test';

const page_file = 'src/routes/+page.svelte';

test.describe('svelterust dev', () => {
	let original = '';
	test.beforeAll(() => {
		original = fs.readFileSync(page_file, 'utf8');
	});
	test.afterAll(() => {
		fs.writeFileSync(page_file, original);
	});

	test('editing a component updates it in place, keeping the rest of the page', async ({ page }) => {
		const errors: string[] = [];
		page.on('pageerror', (e) => errors.push(e.message));
		await page.goto('/');
		await page.waitForFunction(() => (window as any).__svelterust_started === true);
		await page.getByTestId('layout-counter').click();
		await page.getByTestId('layout-counter').click();
		await expect(page.getByTestId('layout-counter')).toHaveText('Layout state: 2');
		await page.evaluate(() => ((window as any).__marker = 'same-document'));

		fs.writeFileSync(page_file, original.replace('<h1>', '<h1 data-testid="edited">Edited: '));
		await expect(page.getByTestId('edited')).toBeVisible({ timeout: 20_000 });
		await expect(page.getByTestId('layout-counter')).toHaveText('Layout state: 2');
		expect(await page.evaluate(() => (window as any).__marker)).toBe('same-document');
		expect(errors).toEqual([]);
	});

	test('imported assets load in development', async ({ page }) => {
		await page.goto('/');
		await expect.poll(() => page.getByTestId('logo').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
	});

	test('a fresh load server-renders the edited component', async ({ request }) => {
		fs.writeFileSync(page_file, original.replace('<h1>', '<h1 data-testid="edited-ssr">'));
		await expect.poll(async () => (await (await request.get('/')).text()).includes('edited-ssr'), { timeout: 30_000 }).toBe(true);
	});
});

test.describe('svelterust dev with remote functions in TypeScript', () => {
	const remote_file = 'src/routes/remote-ts/notes.remote.ts';
	let original = '';
	test.beforeAll(() => {
		original = fs.readFileSync(remote_file, 'utf8');
	});
	test.afterAll(() => {
		fs.writeFileSync(remote_file, original);
	});

	test('they run on the dev server, and an edit reaches the server', async ({ page, request }) => {
		await page.goto('/remote-ts');
		await page.waitForFunction(() => (window as any).__svelterust_started === true);
		const before = await page.getByTestId('toggle-1').textContent();
		await page.getByTestId('toggle-1').click();
		await expect(page.getByTestId('toggle-1')).toHaveText(before === 'Done' ? 'Undo' : 'Done');

		const edited = original.replace(
			'export const notes = query(() => rust.notes());',
			'export const notes = query(async () => (await rust.notes()).map((n) => ({ ...n, text: n.text.toUpperCase() })));'
		);
		expect(edited).not.toBe(original);
		fs.writeFileSync(remote_file, edited);
		await expect
			.poll(async () => (await (await request.get('/remote-ts')).text()).includes('TRY REMOTE FUNCTIONS IN TYPESCRIPT'), {
				timeout: 30_000
			})
			.toBe(true);
	});
});
