import { expect, test } from '@playwright/test';

test.describe('server-sent events', () => {
	test('the sse helper streams events with keep-alive and no proxy buffering', async ({ request }) => {
		const res = await request.get('/api/sse');
		expect(res.status()).toBe(200);
		expect(res.headers()['content-type']).toContain('text/event-stream');
		expect(res.headers()['x-accel-buffering']).toBe('no');
		const body = await res.text();
		expect(body).toContain('event: tick');
		expect(body).toMatch(/data: 0/);
		expect(body).toMatch(/data: 1/);
		expect(body).toMatch(/data: 2/);
	});
});
