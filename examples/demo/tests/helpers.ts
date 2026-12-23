import type { Page } from '@playwright/test';

/** Clicks before hydration do not reach Svelte handlers. */
export async function hydrated(page: Page) {
	await page.waitForFunction(() => (window as any).__svelterust_started === true);
}

/** Lets a test tell a client-side navigation from a full reload. */
export async function mark(page: Page) {
	await page.evaluate(() => ((window as any).__marker = 'same-document'));
}

export async function marked(page: Page) {
	return page.evaluate(() => (window as any).__marker === 'same-document');
}
