import { expect, test } from '@playwright/test';

test('the home page renders a greeting from Rust', async ({ page }) => {
	await page.goto('/');
	await expect(page.locator('h1')).toHaveText('Hello, SvelteKit, from Rust');
});

test('todos are kept by Rust, with and without JavaScript', async ({ page, javaScriptEnabled }) => {
	const text = `todo ${javaScriptEnabled ? 'js' : 'no-js'} ${Date.now()}`;
	await page.goto('/todos');
	await page.waitForLoadState('networkidle');
	const open = Number((await page.locator('.count').textContent())?.split(' ')[0]);

	if (javaScriptEnabled) {
		let navigations = 0;
		page.on('framenavigated', (frame) => frame === page.mainFrame() && navigations++);
		await page.getByLabel('New todo').fill(text);
		await page.getByRole('button', { name: 'Add' }).click();
		await expect(page.getByText(text)).toBeVisible();
		await expect(page.locator('.count')).toHaveText(`${open + 1} open`);
		expect(navigations).toBe(0);
	} else {
		await page.getByLabel('New todo').fill(text);
		await Promise.all([page.waitForNavigation(), page.getByRole('button', { name: 'Add' }).click()]);
		await expect(page.getByText(text)).toBeVisible();
		await expect(page.locator('.count')).toHaveText(`${open + 1} open`);
	}

	const item = page.locator('li', { hasText: text });
	if (javaScriptEnabled) {
		await item.getByRole('button', { name: 'Done' }).click();
	} else {
		await Promise.all([page.waitForNavigation(), item.getByRole('button', { name: 'Done' }).click()]);
	}
	await expect(page.locator('li', { hasText: text }).getByRole('button')).toHaveText('Undo');
});

test('an empty todo reports the failure from the action', async ({ page, javaScriptEnabled }) => {
	await page.goto('/todos');
	await page.waitForLoadState('networkidle');
	if (javaScriptEnabled) {
		await page.getByRole('button', { name: 'Add' }).click();
	} else {
		await Promise.all([page.waitForNavigation(), page.getByRole('button', { name: 'Add' }).click()]);
	}
	await expect(page.locator('.error')).toHaveText('Write something first.');
});

test('streamed data from Rust fills in after the page arrives', async ({ page, javaScriptEnabled }) => {
	await page.goto('/stream');
	await expect(page.locator('.now')).toContainText('Rendered at');
	if (javaScriptEnabled) {
		await expect(page.locator('.streamed')).toHaveText('Hello, a streamed promise, from Rust');
	} else {
		// SvelteKit fills streamed promises in with a script, so without one the page keeps
		// its pending state.
		await expect(page.locator('.pending')).toBeVisible();
	}
});

test('client-side navigation loads data without a full reload', async ({ page, javaScriptEnabled }) => {
	test.skip(!javaScriptEnabled, 'needs the client router');
	await page.goto('/');
	await page.waitForLoadState('networkidle');
	await page.evaluate(() => ((window as any).marker = 'kept'));
	await page.getByRole('link', { name: 'Todos' }).click();
	await expect(page.locator('h1')).toHaveText('Todos');
	expect(await page.evaluate(() => (window as any).marker)).toBe('kept');
});

test('a remote form validates with its schema and adds through Rust', async ({ page, javaScriptEnabled }) => {
	const text = `remote ${javaScriptEnabled ? 'js' : 'no-js'} ${Date.now()}`;
	await page.goto('/remote');
	await page.waitForLoadState('networkidle');
	let navigations = 0;
	page.on('framenavigated', (frame) => frame === page.mainFrame() && navigations++);
	const submit = async () => {
		const click = page.getByRole('button', { name: 'Add' }).click();
		await (javaScriptEnabled ? click : Promise.all([page.waitForNavigation(), click]));
	};

	await page.getByLabel('New todo').fill('   ');
	await submit();
	await expect(page.locator('.error')).toHaveText('Write something first.');

	await page.getByLabel('New todo').fill(`  ${text}  `);
	await submit();
	await expect(page.locator('.added')).toHaveText(`Added ${text}.`);
	await expect(page.locator('li', { hasText: text })).toBeVisible();
	await expect(page.locator('.error')).toHaveCount(0);
	if (javaScriptEnabled) expect(navigations).toBe(0);
});

test('a remote command toggles a todo in Rust and refreshes the query', async ({ page, javaScriptEnabled }) => {
	test.skip(!javaScriptEnabled, 'commands are called from the browser');
	const text = `command ${Date.now()}`;
	await page.goto('/remote');
	await page.waitForLoadState('networkidle');
	await page.getByLabel('New todo').fill(text);
	await page.getByRole('button', { name: 'Add' }).click();
	const item = page.locator('li', { hasText: text });
	await item.getByRole('button', { name: 'Done' }).click();
	await expect(item.getByRole('button')).toHaveText('Undo');
	await page.reload();
	await expect(page.locator('li', { hasText: text }).getByRole('button')).toHaveText('Undo');
});

test('a data-sveltekit-reload link does a full page load', async ({ page, javaScriptEnabled }) => {
	test.skip(!javaScriptEnabled, 'without JavaScript every link is a full page load');
	await page.goto('/todos');
	await page.waitForLoadState('networkidle');
	await page.evaluate(() => ((window as any).marker = 'kept'));
	await page.getByRole('link', { name: 'Home (full reload)' }).click();
	await expect(page.locator('h1')).toHaveText('Hello, SvelteKit, from Rust');
	expect(await page.evaluate(() => (window as any).marker)).toBeUndefined();
});

test('a live query streams values from Rust, rendering the first on the server', async ({ page, javaScriptEnabled }) => {
	await page.goto('/live');
	if (!javaScriptEnabled) {
		await expect(page.locator('.tick')).toHaveText('Hello, tick 1, from Rust');
		return;
	}
	await expect(page.locator('.tick')).toHaveText('Hello, tick 3, from Rust');
	await expect(page.locator('.state')).toHaveText('done');
});

test('a Rust WebSocket route works next to SvelteKit', async ({ page, javaScriptEnabled }) => {
	test.skip(!javaScriptEnabled, 'WebSockets are opened from the browser');
	await page.goto('/live');
	await page.waitForLoadState('networkidle');
	await page.getByRole('button', { name: 'Echo' }).click();
	await expect(page.locator('.echoed')).toHaveText('HELLO');
});
