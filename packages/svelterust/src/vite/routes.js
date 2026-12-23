import fs from 'node:fs';
import path from 'node:path';

const PAGE_RE = /^\+page(@[^.]*)?\.svelte$/;
const LAYOUT_RE = /^\+layout(@[^.]*)?\.svelte$/;
const UNIVERSAL_EXT = ['.ts', '.js'];

/**
 * @typedef {{ name: string, matcher: string | null, optional: boolean, rest: boolean, chained: boolean }} RouteParam
 * @typedef {{
 *   index: number,
 *   kind: 'layout' | 'error' | 'page',
 *   id: string,
 *   component: string | null,
 *   universal: string | null,
 *   server: string | null,
 *   reset: string | null,
 * }} RouteNode
 * @typedef {{
 *   id: string,
 *   pattern: string,
 *   params: RouteParam[],
 *   layouts: (number | null)[],
 *   errors: (number | null)[],
 *   page: number | null,
 *   endpoint: string | null,
 * }} Route
 */

/**
 * Node 0 is always the root layout and node 1 the root error page, even when the files do not
 * exist.
 *
 * @param {string} routes_dir absolute path
 * @param {string} cwd project root, used to make paths relative
 */
export function scan_routes(routes_dir, cwd) {
	/** @type {RouteNode[]} */
	const nodes = [];
	/** @type {Map<string, { layout: number | null, error: number | null, page: number | null, endpoint: string | null, page_reset: string | null }>} */
	const dirs = new Map();

	const rel = (/** @type {string} */ file) => path.relative(cwd, file).split(path.sep).join('/');

	/** @param {string} dir @param {string[]} segments */
	function walk(dir, segments) {
		const id = '/' + segments.join('/');
		const entries = fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }) : [];
		entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
		const files = entries.filter((e) => e.isFile()).map((e) => e.name);
		const find_universal = (/** @type {string} */ base) => {
			for (const ext of UNIVERSAL_EXT) {
				if (files.includes(base + ext)) return rel(path.join(dir, base + ext));
			}
			return null;
		};
		const server_file = (/** @type {string} */ name) =>
			files.includes(name) ? rel(path.join(dir, name)) : null;

		for (const f of files) {
			if (/^\+(page|layout)\.server\.(ts|js)$/.test(f)) {
				throw new Error(
					`${rel(path.join(dir, f))}: server load functions are written in Rust. Rename it to ${f.replace(/\.(ts|js)$/, '.rs')}`
				);
			}
			if (/^\+server\.(ts|js)$/.test(f)) {
				throw new Error(`${rel(path.join(dir, f))}: endpoints are written in Rust. Rename it to +server.rs`);
			}
			if (f.startsWith('+') && !/^\+(page|layout|error|server)(@[^.]*)?\.(svelte|ts|js|server\.rs|rs)$/.test(f)) {
				throw new Error(`Unrecognized route file ${rel(path.join(dir, f))}`);
			}
		}

		const entry = { layout: null, error: null, page: null, endpoint: null, page_reset: null };

		const layout_file = files.find((f) => LAYOUT_RE.test(f)) ?? null;
		const layout_universal = find_universal('+layout');
		const layout_server = server_file('+layout.server.rs');
		if (layout_file || layout_universal || layout_server || segments.length === 0) {
			const reset = layout_file ? (LAYOUT_RE.exec(layout_file)?.[1]?.slice(1) ?? null) : null;
			/** @type {RouteNode} */
			const node = {
				index: -1,
				kind: 'layout',
				id,
				component: layout_file ? rel(path.join(dir, layout_file)) : null,
				universal: layout_universal,
				server: layout_server,
				reset
			};
			entry.layout = /** @type {any} */ (node);
		}

		const error_file = files.includes('+error.svelte') ? rel(path.join(dir, '+error.svelte')) : null;
		if (error_file || segments.length === 0) {
			entry.error = /** @type {any} */ ({
				index: -1,
				kind: 'error',
				id,
				component: error_file,
				universal: null,
				server: null,
				reset: null
			});
		}

		const page_file = files.find((f) => PAGE_RE.test(f)) ?? null;
		const page_universal = find_universal('+page');
		const page_server = server_file('+page.server.rs');
		if ((page_universal || page_server) && !page_file) {
			throw new Error(`${id}: +page.ts and +page.server.rs need a +page.svelte next to them`);
		}
		if (page_file) {
			entry.page_reset = PAGE_RE.exec(page_file)?.[1]?.slice(1) ?? null;
			entry.page = /** @type {any} */ ({
				index: -1,
				kind: 'page',
				id,
				component: rel(path.join(dir, page_file)),
				universal: page_universal,
				server: page_server,
				reset: entry.page_reset
			});
		}
		entry.endpoint = server_file('+server.rs');

		dirs.set(id === '/' ? '/' : id, /** @type {any} */ (entry));

		for (const e of entries) {
			if (e.isDirectory() && !e.name.startsWith('.') && !e.name.startsWith('_')) {
				walk(path.join(dir, e.name), [...segments, e.name]);
			}
		}
	}

	walk(routes_dir, []);

	const root = /** @type {any} */ (dirs.get('/'));
	root.layout.index = nodes.push(root.layout) - 1;
	root.error.index = nodes.push(root.error) - 1;
	for (const [, entry] of dirs) {
		for (const key of /** @type {const} */ (['layout', 'error', 'page'])) {
			const node = /** @type {any} */ (entry)[key];
			if (node && node.index === -1) node.index = nodes.push(node) - 1;
		}
	}

	/** @type {Route[]} */
	const routes = [];
	for (const [id, entry] of dirs) {
		if (!entry.page && !entry.endpoint) continue;
		const { pattern, params } = parse_route_id(id);
		const chain = ancestor_ids(id);

		/** @type {{ id: string, layout: number | null, error: number | null }[]} */
		let levels = chain.map((dir_id) => {
			const d = /** @type {any} */ (dirs.get(dir_id));
			return { id: dir_id, layout: d?.layout?.index ?? null, error: d?.error?.index ?? null };
		});

		if (entry.page) levels = apply_resets(levels, entry.page_reset, nodes);

		const trimmed = levels.filter((l, i) => l.layout !== null || l.error !== null || i === levels.length - 1);
		routes.push({
			id,
			pattern,
			params,
			layouts: trimmed.map((l) => l.layout),
			errors: trimmed.map((l) => l.error),
			page: entry.page ? /** @type {any} */ (entry.page).index : null,
			endpoint: entry.endpoint
		});
	}

	routes.sort(compare_routes);
	return { nodes, routes };
}

/**
 * A page reset keeps the layouts up to the target. A layout reset also keeps the layout itself.
 *
 * @param {{ id: string, layout: number | null, error: number | null }[]} levels
 * @param {string | null} page_reset
 * @param {RouteNode[]} nodes
 */
function apply_resets(levels, page_reset, nodes) {
	const out = levels.map((l) => ({ ...l }));
	let i = out.length - 1;
	if (page_reset !== null) {
		const target = find_reset_target(out.slice(0, i + 1), page_reset);
		for (let j = target + 1; j <= i; j++) out[j].layout = null;
		i = target;
	}
	for (; i > 0; i--) {
		const layout = out[i].layout !== null ? nodes[/** @type {number} */ (out[i].layout)] : null;
		if (layout?.reset == null) continue;
		const target = find_reset_target(out.slice(0, i), layout.reset);
		for (let j = target + 1; j < i; j++) out[j].layout = null;
		i = target + 1;
	}
	return out;
}

/**
 * `@` resets to the root layout. `@(group)` and `@segment` reset to the nearest ancestor with that
 * name.
 *
 * @param {{ id: string }[]} levels
 * @param {string} target
 */
function find_reset_target(levels, target) {
	if (target === '') return 0;
	for (let i = levels.length - 1; i >= 0; i--) {
		const segs = levels[i].id.split('/');
		if (segs[segs.length - 1] === target) return i;
	}
	throw new Error(`Layout reset target "${target}" is not an ancestor`);
}

/** @param {string} id */
function ancestor_ids(id) {
	if (id === '/') return ['/'];
	const segs = id.slice(1).split('/');
	const out = ['/'];
	for (let i = 1; i <= segs.length; i++) out.push('/' + segs.slice(0, i).join('/'));
	return out;
}

const PARAM_RE = /\[(\[)?(\.\.\.)?(\w+?)(?:=(\w+))?\]\]?/g;

/**
 * The pattern must be valid in JavaScript and in Rust's `regex` crate.
 *
 * @param {string} id
 */
export function parse_route_id(id) {
	/** @type {RouteParam[]} */
	const params = [];
	const segments = id === '/' ? [] : id.slice(1).split('/').filter((s) => !/^\(.+\)$/.test(s));

	if (segments.length === 0) return { pattern: '^/$', params };

	let pattern = '^';
	for (const segment of segments) {
		const rest = /^\[\.\.\.(\w+)(?:=(\w+))?\]$/.exec(segment);
		if (rest) {
			params.push({ name: rest[1], matcher: rest[2] ?? null, optional: true, rest: true, chained: true });
			pattern += '(?:/(.*))?';
			continue;
		}
		const optional = /^\[\[(\w+)(?:=(\w+))?\]\]$/.exec(segment);
		if (optional) {
			params.push({ name: optional[1], matcher: optional[2] ?? null, optional: true, rest: false, chained: true });
			pattern += '(?:/([^/]+))?';
			continue;
		}
		pattern += '/';
		let last = 0;
		for (const m of segment.matchAll(PARAM_RE)) {
			if (m[1]) throw new Error(`${id}: optional parameters must be a whole segment`);
			if (m[2]) throw new Error(`${id}: rest parameters must be a whole segment`);
			pattern += escape_static(segment.slice(last, m.index));
			params.push({ name: m[3], matcher: m[4] ?? null, optional: false, rest: false, chained: false });
			pattern += '([^/]+?)';
			last = /** @type {number} */ (m.index) + m[0].length;
		}
		pattern += escape_static(segment.slice(last));
	}
	pattern += '/?$';
	return { pattern, params };
}

/** @param {string} str */
function escape_static(str) {
	return decode_escapes(str).replace(/[.*+?^${}()|[\]\\/]/g, (c) => (c === '/' ? '/' : '\\' + c));
}

/**
 * `[x+2f]` and `[u+00e9]`.
 *
 * @param {string} str
 */
function decode_escapes(str) {
	return str.replace(/\[([ux])\+([0-9a-f]+)\]/gi, (_, kind, hex) =>
		String.fromCodePoint(parseInt(hex, 16))
	);
}

/**
 * Static segments come first, then matchers, required parameters, optional parameters and rest
 * parameters.
 *
 * @param {Route} a
 * @param {Route} b
 */
export function compare_routes(a, b) {
	const sa = route_segments(a.id);
	const sb = route_segments(b.id);
	const len = Math.max(sa.length, sb.length);
	for (let i = 0; i < len; i++) {
		const x = sa[i];
		const y = sb[i];
		if (!x) return y.rest || y.optional ? -1 : 1;
		if (!y) return x.rest || x.optional ? 1 : -1;
		if (x.rank !== y.rank) return y.rank - x.rank;
		if (x.static_len !== y.static_len) return y.static_len - x.static_len;
	}
	if (!!a.page !== !!b.page) return a.page ? -1 : 1;
	return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/** @param {string} id */
function route_segments(id) {
	const segs = id === '/' ? [] : id.slice(1).split('/').filter((s) => !/^\(.+\)$/.test(s));
	return segs.map((s) => {
		const rest = /^\[\.\.\.\w+(=\w+)?\]$/.exec(s);
		if (rest) return { rank: rest[1] ? 1 : 0, rest: true, optional: true, static_len: 0 };
		const opt = /^\[\[\w+(=\w+)?\]\]$/.exec(s);
		if (opt) return { rank: opt[1] ? 3 : 2, rest: false, optional: true, static_len: 0 };
		const dynamic = [...s.matchAll(PARAM_RE)];
		if (dynamic.length === 0) return { rank: 6, rest: false, optional: false, static_len: s.length };
		const matched = dynamic.some((m) => m[4]);
		const static_len = s.replace(PARAM_RE, '').length;
		return { rank: static_len > 0 ? 5 : matched ? 4 : 3.5, rest: false, optional: false, static_len };
	});
}

/**
 * @param {string} params_dir
 * @param {string} cwd
 */
export function scan_matchers(params_dir, cwd) {
	if (!fs.existsSync(params_dir)) return {};
	/** @type {Record<string, string>} */
	const out = {};
	for (const f of fs.readdirSync(params_dir).sort()) {
		const m = /^(\w+)\.(ts|js)$/.exec(f);
		if (m && !f.endsWith('.test.ts') && !f.endsWith('.spec.ts')) {
			out[m[1]] = path.relative(cwd, path.join(params_dir, f)).split(path.sep).join('/');
		}
	}
	return out;
}
