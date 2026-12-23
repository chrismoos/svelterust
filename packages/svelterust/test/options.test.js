import { expect, test } from 'vitest';
import { static_page_options } from '../src/vite/options.js';
import { svelterust } from '../src/vite/index.js';

test('literal page options are read from the source', () => {
	const source = `
		export const ssr = false;
		export const csr: boolean = true
		export const prerender = 'auto';
		export const trailingSlash = "always" as const;
	`;
	expect(static_page_options(source)).toEqual({
		options: { ssr: false, csr: true, prerender: 'auto', trailingSlash: 'always' },
		dynamic: false
	});
});

test('load and entries are reported as flags however they are exported', () => {
	expect(static_page_options('export async function load() {}\nexport const entries = () => [];').options).toEqual({
		load: true,
		entries: true
	});
	expect(static_page_options('const load = () => ({});\nexport { load };').options).toEqual({ load: true });
});

test('an option that is not a literal marks the module dynamic', () => {
	expect(static_page_options("import { dev } from '$app/env';\nexport const ssr = dev;").dynamic).toBe(true);
	expect(static_page_options('const ssr = false;\nexport { ssr };').dynamic).toBe(true);
	expect(static_page_options("export * from './shared';").dynamic).toBe(true);
});

test('comments and strings are not mistaken for exports', () => {
	const source = `
		// export const ssr = false;
		/* export const csr = false; */
		const text = "export const prerender = true;";
		export const load = () => text;
	`;
	expect(static_page_options(source)).toEqual({ options: { load: true }, dynamic: false });
});

test('an empty public prefix is refused', () => {
	expect(() => svelterust({ publicPrefix: '' })).toThrow(/publicPrefix must not be empty/);
});
