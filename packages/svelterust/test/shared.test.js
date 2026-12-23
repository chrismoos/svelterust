import { describe, expect, test } from 'vitest';
import { data_url, empty_uses, exec, make_trackable, revive_streams, run_universal_load } from '../src/runtime/shared.js';

describe('exec', () => {
	const params = [
		{ name: 'id', matcher: 'integer', optional: false, rest: false, chained: false },
		{ name: 'rest', matcher: null, optional: true, rest: true, chained: true }
	];
	const matchers = { integer: (/** @type {string} */ p) => /^\d+$/.test(p) };

	test('decodes captures and fills missing rest parameters', () => {
		expect(exec(/** @type {any} */ (['', '42', undefined]), params, matchers)).toEqual({ id: '42', rest: '' });
		expect(exec(/** @type {any} */ (['', '7', 'a%20b/c']), params, matchers)).toEqual({ id: '7', rest: 'a b/c' });
	});

	test('a rejecting matcher means no match', () => {
		expect(exec(/** @type {any} */ (['', 'abc', undefined]), params, matchers)).toBeUndefined();
	});

	test('malformed percent-encoding means no match', () => {
		expect(exec(/** @type {any} */ (['', '%E0%A4%A', undefined]), [{ ...params[0], matcher: null }], {})).toBeUndefined();
	});
});

describe('data_url', () => {
	test('appends __data.json and keeps the trailing slash as a parameter', () => {
		expect(data_url(new URL('http://x/blog/a?q=1#h'), '01').href).toBe(
			'http://x/blog/a/__data.json?q=1&x-sveltekit-invalidated=01'
		);
		expect(data_url(new URL('http://x/blog/'), null).href).toBe('http://x/blog/__data.json?x-sveltekit-trailing-slash=1');
		expect(data_url(new URL('http://x/'), null).href).toBe('http://x/__data.json');
	});
});

describe('revive_streams', () => {
	test('replaces placeholders anywhere in the data', () => {
		const data = { a: 1, b: { __svelterust_stream: 5 }, c: [{ __svelterust_stream: 6 }], d: { __svelterust_stream: 'x' } };
		const out = revive_streams(data, (id) => /** @type {any} */ (`promise ${id}`));
		expect(out).toEqual({ a: 1, b: 'promise 5', c: ['promise 6'], d: { __svelterust_stream: 'x' } });
	});
});

describe('universal load tracking', () => {
	test('records the params, search params and parent a load reads', async () => {
		const uses = empty_uses();
		await run_universal_load({
			load: async (/** @type {any} */ e) => {
				e.params.slug;
				e.url.searchParams.get('page');
				await e.parent();
				e.depends('app:thing');
				e.untrack(() => e.url.pathname);
				return {};
			},
			url: new URL('http://x/blog/a?page=2'),
			params: { slug: 'a', other: 'b' },
			route: { id: '/blog/[slug]' },
			data: null,
			parent: async () => ({}),
			fetch,
			set_headers: () => {},
			uses
		});
		expect([...uses.params]).toEqual(['slug']);
		expect([...uses.search_params]).toEqual(['page']);
		expect(uses.parent).toBe(true);
		expect(uses.url).toBe(false);
		expect([...uses.dependencies]).toEqual(['app:thing']);
	});

	test('reading the pathname marks the whole URL as used', () => {
		let url_used = false;
		const url = make_trackable(new URL('http://x/a'), () => (url_used = true), () => {});
		url.pathname;
		expect(url_used).toBe(true);
	});

	test('a load must return an object', async () => {
		await expect(
			run_universal_load({
				load: () => [1],
				url: new URL('http://x/'),
				params: {},
				route: { id: '/' },
				data: null,
				parent: async () => ({}),
				fetch,
				set_headers: () => {},
				uses: empty_uses()
			})
		).rejects.toThrow(/must return an object/);
	});
});
