import { expect, test } from '@playwright/test';

test('the fleet statistics render on the server and then keep streaming', async ({ page }) => {
	await page.goto('/');
	const first = Number(await page.getByTestId('events').textContent());
	await expect(page.getByTestId('events')).not.toHaveText(String(first));
});

test('the socket brings the device feed and lists this console', async ({ page }) => {
	await page.goto('/');
	await expect(page.getByTestId('status')).toHaveText('open');
	const me = (await page.getByTestId('operator').textContent())!;
	await expect(page.getByTestId('operators')).toContainText(me);
	await expect(page.getByTestId('feed').locator('tr').first()).toBeVisible();
});

test('a ping from one tab and a note reach every tab, and the operator list follows tabs', async ({ context }) => {
	const one = await context.newPage();
	const two = await context.newPage();
	await one.goto('/');
	await two.goto('/');
	await expect(one.getByTestId('status')).toHaveText('open');
	await expect(two.getByTestId('status')).toHaveText('open');
	const name = (await two.getByTestId('operator').textContent())!;
	await expect(one.getByTestId('operators')).toContainText(name);

	await two.getByTestId('device').fill('BEEF');
	await two.getByTestId('device').press('Enter');
	await expect(one.getByTestId('log')).toContainText(`${name} pinged dev-beef`);
	await expect(one.getByTestId('feed')).toContainText('dev-beef');

	await two.getByTestId('note').fill('checking gateway 4');
	await two.getByTestId('note').press('Enter');
	await expect(one.getByTestId('log')).toContainText(`${name} checking gateway 4`);

	await expect(one.getByTestId('consoles')).toHaveText('2 consoles open');
	await two.close();
	await expect(one.getByTestId('consoles')).toHaveText('1 console open');
	await expect(one.getByTestId('operators')).not.toContainText(name);
});

test('a refused command explains itself, and pausing stops the feed for this tab only', async ({ page }) => {
	await page.goto('/');
	await expect(page.getByTestId('status')).toHaveText('open');
	await page.getByTestId('device').fill('nope');
	await page.getByTestId('device').press('Enter');
	await expect(page.getByTestId('rejected')).toContainText('4 hex digits');

	await page.getByTestId('pause').click();
	await expect(page.getByTestId('pause')).toHaveText('Resume');
	const rows = await page.getByTestId('feed').locator('tr').count();
	await page.waitForTimeout(2000);
	expect(await page.getByTestId('feed').locator('tr').count()).toBe(rows);
	await page.getByTestId('pause').click();
	await expect(page.getByTestId('feed').locator('tr')).not.toHaveCount(rows);
});
