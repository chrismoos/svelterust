import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { compare_routes, parse_route_id, scan_routes } from '../src/vite/routes.js';
import { scan_js_remote_functions, scan_remote_functions } from '../src/vite/index.js';

/** @type {string[]} */
const temp_dirs = [];

/** @param {Record<string, string>} files */
function project(files) {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'svelterust-routes-'));
	temp_dirs.push(dir);
	for (const [file, content] of Object.entries(files)) {
		const full = path.join(dir, file);
		fs.mkdirSync(path.dirname(full), { recursive: true });
		fs.writeFileSync(full, content);
	}
	return dir;
}

afterEach(() => {
	for (const dir of temp_dirs.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

/** @param {string} id @param {string} path */
function match(id, path) {
	const { pattern } = parse_route_id(id);
	return new RegExp(pattern).exec(path)?.slice(1) ?? null;
}

describe('parse_route_id', () => {
	test('static routes match with or without a trailing slash', () => {
		expect(match('/about', '/about')).toEqual([]);
		expect(match('/about', '/about/')).toEqual([]);
		expect(match('/about', '/about/more')).toBeNull();
		expect(match('/', '/')).toEqual([]);
	});

	test('dynamic, optional and rest parameters', () => {
		expect(match('/blog/[slug]', '/blog/hello')).toEqual(['hello']);
		expect(match('/[[lang]]/docs', '/docs')).toEqual([undefined]);
		expect(match('/[[lang]]/docs', '/fr/docs')).toEqual(['fr']);
		expect(match('/files/[...path]', '/files')).toEqual([undefined]);
		expect(match('/files/[...path]', '/files/a/b/c')).toEqual(['a/b/c']);
	});

	test('several parameters inside one segment', () => {
		expect(match('/v[major]-[minor]', '/v1-2')).toEqual(['1', '2']);
		const { params } = parse_route_id('/v[major]-[minor=int]');
		expect(params.map((p) => [p.name, p.matcher])).toEqual([
			['major', null],
			['minor', 'int']
		]);
	});

	test('groups do not appear in the URL', () => {
		expect(match('/(marketing)/pricing', '/pricing')).toEqual([]);
		expect(match('/(marketing)/pricing', '/marketing/pricing')).toBeNull();
	});

	test('escape sequences and regex characters are literal', () => {
		expect(match('/a[x+2e]b', '/a.b')).toEqual([]);
		expect(match('/a[x+2e]b', '/axb')).toBeNull();
		expect(match('/c++', '/c++')).toEqual([]);
	});

	test('the pattern compiles in Rust regex syntax too: no lookarounds', () => {
		for (const id of ['/blog/[slug]', '/[[lang]]/[...rest]', '/v[a]-[b=int]']) {
			expect(parse_route_id(id).pattern).not.toMatch(/\(\?[=!<]/);
		}
	});
});

describe('compare_routes', () => {
	/** @param {string[]} ids */
	const sorted = (ids) =>
		ids
			.map((id) => ({ id, page: 1, pattern: '', params: [], layouts: [], errors: [], endpoint: null }))
			.sort(compare_routes)
			.map((r) => r.id);

	test('static beats matched beats plain parameters beats rest', () => {
		expect(sorted(['/[...rest]', '/[slug]', '/[id=integer]', '/about'])).toEqual([
			'/about',
			'/[id=integer]',
			'/[slug]',
			'/[...rest]'
		]);
	});

	test('a partly static segment beats a fully dynamic one', () => {
		expect(sorted(['/[slug]', '/v[version]'])).toEqual(['/v[version]', '/[slug]']);
	});

	test('optional parameters lose to required ones', () => {
		expect(sorted(['/[[lang]]', '/[slug]'])).toEqual(['/[slug]', '/[[lang]]']);
	});
});

describe('scan_routes', () => {
	test('reserves the root layout and error nodes', () => {
		const cwd = project({ 'src/routes/+page.svelte': '' });
		const { nodes, routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		expect(nodes[0]).toMatchObject({ kind: 'layout', id: '/', component: null });
		expect(nodes[1]).toMatchObject({ kind: 'error', id: '/', component: null });
		expect(routes).toEqual([
			expect.objectContaining({ id: '/', layouts: [0], errors: [1], page: 2 })
		]);
	});

	test('levels line up layouts and error pages along the path', () => {
		const cwd = project({
			'src/routes/+layout.svelte': '',
			'src/routes/blog/+layout.svelte': '',
			'src/routes/blog/+error.svelte': '',
			'src/routes/blog/[slug]/+page.svelte': '',
			'src/routes/blog/[slug]/+page.server.rs': 'pub async fn load() {}'
		});
		const { nodes, routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		const route = routes.find((r) => r.id === '/blog/[slug]');
		const blog_layout = nodes.findIndex((n) => n.kind === 'layout' && n.id === '/blog');
		const blog_error = nodes.findIndex((n) => n.kind === 'error' && n.id === '/blog');
		expect(route?.layouts).toEqual([0, blog_layout, null]);
		expect(route?.errors).toEqual([1, blog_error, null]);
		expect(nodes[/** @type {number} */ (route?.page)].server).toBe('src/routes/blog/[slug]/+page.server.rs');
	});

	test('a page reset keeps only the layouts up to its target', () => {
		const cwd = project({
			'src/routes/(app)/+layout.svelte': '',
			'src/routes/(app)/admin/+layout.svelte': '',
			'src/routes/(app)/admin/settings/+page@(app).svelte': '',
			'src/routes/(app)/admin/root/+page@.svelte': ''
		});
		const { nodes, routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		const app = nodes.findIndex((n) => n.kind === 'layout' && n.id === '/(app)');
		const settings = routes.find((r) => r.id === '/(app)/admin/settings');
		expect(settings?.layouts.filter((l) => l !== null)).toEqual([0, app]);
		const root = routes.find((r) => r.id === '/(app)/admin/root');
		expect(root?.layouts.filter((l) => l !== null)).toEqual([0]);
	});

	test('a layout reset skips the layouts between it and its target', () => {
		const cwd = project({
			'src/routes/(app)/+layout.svelte': '',
			'src/routes/(app)/admin/+layout@.svelte': '',
			'src/routes/(app)/admin/+page.svelte': ''
		});
		const { nodes, routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		const admin = nodes.findIndex((n) => n.kind === 'layout' && n.id === '/(app)/admin');
		expect(routes.find((r) => r.id === '/(app)/admin')?.layouts.filter((l) => l !== null)).toEqual([0, admin]);
	});

	test('endpoint-only directories become routes without a page', () => {
		const cwd = project({ 'src/routes/api/+server.rs': 'pub async fn GET() {}' });
		const { routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		expect(routes.find((r) => r.id === '/api')).toMatchObject({ page: null, endpoint: 'src/routes/api/+server.rs' });
	});

	test('JavaScript server files are rejected with a pointer to Rust', () => {
		const cwd = project({ 'src/routes/+page.svelte': '', 'src/routes/+page.server.ts': '' });
		expect(() => scan_routes(path.join(cwd, 'src/routes'), cwd)).toThrow(/written in Rust/);
	});

	test('directories starting with _ or . are private', () => {
		const cwd = project({ 'src/routes/_components/+page.svelte': '', 'src/routes/+page.svelte': '' });
		const { routes } = scan_routes(path.join(cwd, 'src/routes'), cwd);
		expect(routes.map((r) => r.id)).toEqual(['/']);
	});
});

describe('scan_remote_functions', () => {
	test('finds public functions per kind and skips private and nested ones', async () => {
		const source = `
			use x::y;
			// pub mod query { pub async fn commented() {} }
			pub mod query {
				use super::*;
				pub async fn likes(Arg(a): Arg<String>) -> Result<u32> { if true { 1 } else { 2 } }
				async fn private() {}
				pub fn sync_one() {}
				mod inner { pub fn nested() {} }
			}
			pub mod command { pub async fn r#like() {} }
			pub mod form { pub async fn comment() {} }
			mod helpers { pub fn not_remote() {} }
		`;
		expect(scan_remote_functions(source)).toEqual([
			{ kind: 'query', name: 'likes' },
			{ kind: 'query', name: 'sync_one' },
			{ kind: 'command', name: 'like' },
			{ kind: 'form', name: 'comment' }
		]);
	});
});

describe('scan_remote_functions live queries and sockets', () => {
	test('finds query_live and socket functions', async () => {
		const source = `
			pub mod query_live { pub async fn stats() -> Result<Live<u32>> { todo!() } }
			pub mod socket { pub async fn console(socket: Socket<In, Out>) {} }
		`;
		expect(scan_remote_functions(source)).toEqual([
			{ kind: 'query_live', name: 'stats' },
			{ kind: 'socket', name: 'console' }
		]);
	});

	test('query.live in a *.remote.ts file points to the Rust form', () => {
		const source = `import { query } from '$app/server';\nexport const ticks = query.live(async function* () {});`;
		expect(() => scan_js_remote_functions(source, 'src/lib/ticks.remote.ts')).toThrow(/pub mod query_live/);
	});
});

describe('scan_remote_functions batches', () => {
	test('finds query_batch functions', async () => {
		expect(scan_remote_functions('pub mod query_batch { pub async fn titles() {} }')).toEqual([{ kind: 'query_batch', name: 'titles' }]);
	});
});

describe('scan_js_remote_functions', () => {
	test('finds the remote functions a *.remote.ts file exports, under any local name', async () => {
		const source = `
			import { command, form as remoteForm, prerender, query } from '$app/server';
			import * as v from 'valibot';
			// export const commented = query(() => 1);
			const MAX = 3;
			export type Shape = { a: number };
			export const list = query(() => []);
			export const one = query.batch(v.number(), async (ids) => (id) => id);
			export const add: unknown = remoteForm(v.object({}), async () => {});
			export const toggle = command<number>(v.number(), async () => {});
			export const limits = prerender(() => ({ MAX }));
		`;
		expect(scan_js_remote_functions(source, 'x.remote.ts')).toEqual([
			{ name: 'list', kind: 'query' },
			{ name: 'one', kind: 'query_batch' },
			{ name: 'add', kind: 'form' },
			{ name: 'toggle', kind: 'command' },
			{ name: 'limits', kind: 'prerender' }
		]);
	});

	test('other exports are refused, as SvelteKit refuses them', async () => {
		const head = `import { query } from '$app/server';\n`;
		expect(() => scan_js_remote_functions(head + 'export function helper() {}', 'x.remote.ts')).toThrow(/may only export remote functions/);
		expect(() => scan_js_remote_functions(head + 'export default query(() => 1);', 'x.remote.ts')).toThrow(/may only export remote functions/);
		expect(() => scan_js_remote_functions(head + 'const a = query(() => 1);\nexport { a };', 'x.remote.ts')).toThrow(/may only export remote functions/);
	});
});
