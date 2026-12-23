import { expect, test } from '@playwright/test';
import { hydrated, mark, marked } from './helpers';

test.describe('live queries', () => {
	test('render their first value on the server, then follow the stream until it ends', async ({ page }) => {
		const streams: string[] = [];
		page.on('request', (r) => r.headers()['accept'] === 'text/event-stream' && streams.push(r.url()));
		await page.goto('/live');
		await expect(page.getByTestId('count')).toHaveText('10');
		await hydrated(page);
		await expect(page.getByTestId('count')).toHaveText('14');
		await expect(page.getByTestId('count-done')).toHaveText('done');
		expect(streams.some((u) => u.includes('/_app/remote/routes/live/feed/counter'))).toBe(true);
	});

	test('keep the last value and show the error that ends them', async ({ page }) => {
		await page.goto('/live');
		await hydrated(page);
		await expect(page.getByTestId('broken-error')).toHaveText('Out of tea');
		await expect(page.getByTestId('broken')).toHaveText('1');
	});
});

test.describe('sockets', () => {
	test('send and receive typed JSON messages', async ({ page }) => {
		await page.goto('/live');
		await hydrated(page);
		await expect(page.getByTestId('echo-status')).toHaveText('open');
		await page.getByTestId('shout').fill('hello');
		await page.getByTestId('shout').press('Enter');
		await expect(page.getByTestId('echo')).toHaveText('> HELLO');
	});

	test('send and receive binary messages as Uint8Array', async ({ page }) => {
		await page.goto('/live');
		await hydrated(page);
		await page.getByTestId('send-bytes').click();
		await expect(page.getByTestId('reversed')).toHaveText('3,2,1');
	});

	test('close for good when the function returns', async ({ page }) => {
		await page.goto('/live');
		await hydrated(page);
		await expect(page.getByTestId('countdown')).toHaveText('3,2,1');
		await expect(page.getByTestId('countdown-status')).toHaveText('closed');
	});

	test('report the error a function fails with and stop', async ({ page }) => {
		await page.goto('/live');
		await hydrated(page);
		await expect(page.getByTestId('denied')).toHaveText('403 Members only');
		await expect(page.getByTestId('denied-status')).toHaveText('closed');
	});

	test('reach every tab in the same room', async ({ context }) => {
		const one = await context.newPage();
		const two = await context.newPage();
		await one.goto('/live');
		await hydrated(one);
		await two.goto('/live');
		await hydrated(two);
		await expect(two.getByTestId('chat-status')).toHaveText('open');
		const name = await two.getByTestId('me').textContent();
		await expect(one.getByTestId('heard')).toContainText(`server: ${name} joined`);
		await two.getByTestId('line').fill('hello from two');
		await two.getByTestId('line').press('Enter');
		await expect(one.getByTestId('heard')).toContainText(`${name}: hello from two`);
		await expect(two.getByTestId('heard')).toContainText(`${name}: hello from two`);
	});

	test('close when the page navigates away, which the rest of the room sees', async ({ context }) => {
		const stays = await context.newPage();
		const leaves = await context.newPage();
		await stays.goto('/live');
		await hydrated(stays);
		await leaves.goto('/live');
		await hydrated(leaves);
		await expect(leaves.getByTestId('chat-status')).toHaveText('open');
		const name = await leaves.getByTestId('me').textContent();
		await mark(leaves);
		await leaves.getByTestId('leave').click();
		await expect(leaves).toHaveURL(/\/$/);
		expect(await marked(leaves)).toBe(true);
		await expect(stays.getByTestId('heard')).toContainText(`server: ${name} left`);
	});
});
