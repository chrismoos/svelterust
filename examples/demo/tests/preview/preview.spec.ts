import { expect, test } from '@playwright/test';

test('vite preview serves the release binary', async ({ page, request }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
	page.on('response', (r) => r.status() >= 400 && errors.push(`${r.status()} ${r.url()}`));
	const res = await request.get('/');
	expect(res.headers()['x-powered-by']).toBe('svelterust');
	expect(await res.text()).toContain('Hello from a Rust load function');
	await page.goto('/todos');
	await page.waitForFunction(() => (window as any).__svelterust_started === true).catch((e) => {
		throw new Error(`${e.message}\n${errors.join('\n')}`);
	});
	await page.getByPlaceholder('What needs doing?').fill('From preview');
	await page.getByRole('button', { name: 'Add', exact: true }).click();
	await expect(page.getByTestId('todos')).toContainText('From preview');
});
