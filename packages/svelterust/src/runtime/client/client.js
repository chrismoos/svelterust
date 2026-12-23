import { hydrate, mount, tick, unmount } from 'svelte';
import * as manifest from 'virtual:svelterust/client-manifest';
import Root from '../components/root.svelte';
import { HttpError, Redirect } from '../kit.js';
import { client_navigating, client_page, client_updated } from '../app/state.svelte.js';
import { data_url, empty_uses, exec, revive_streams, run_universal_load } from '../shared.js';
import { native_fetch, init_fetch_cache, cached_fetch } from './fetcher.js';
import { root_props } from './props.svelte.js';
import { assets, base, set_matcher, set_paths } from '../app/paths.js';
import { decode, set_transport } from '../transport.js';

set_transport(manifest.hooks.transport);

const HISTORY_INDEX = 'sveltekit:history';
const NAVIGATION_INDEX = 'sveltekit:navigation';
const PAGE_STATE = 'sveltekit:states';
const SCROLL_KEY = 'sveltekit:scroll';
const SNAPSHOT_KEY = 'sveltekit:snapshot';

/**
 * @typedef {import('../shared.js').Uses} Uses
 * @typedef {{ component: any, module: Record<string, any>, universal: Record<string, any> | null }} LoadedNode
 * @typedef {{
 *   id: string,
 *   exec: (path: string) => Record<string, string> | undefined,
 *   layouts: (number | null)[],
 *   errors: (number | null)[],
 *   page: number | null,
 * }} ClientRoute
 * @typedef {{ type: 'data', data: any, uses: Record<string, any> } | { type: 'skip' } | { type: 'error', status: number, error: App.Error } | null} ServerNode
 * @typedef {{
 *   index: number,
 *   loaded: LoadedNode,
 *   server: ServerNode,
 *   server_data: any,
 *   server_uses: Uses,
 *   universal_data: any,
 *   uses: Uses,
 *   data: Record<string, any>,
 * }} BranchNode
 * @typedef {{
 *   url: URL,
 *   route: ClientRoute | null,
 *   params: Record<string, string>,
 *   branch: (BranchNode | null)[],
 *   error: App.Error | null,
 *   status: number,
 * }} NavigationState
 */

/** @type {ClientRoute[]} */
const routes = manifest.routes.map((/** @type {any} */ r) => {
	const pattern = new RegExp(r.pattern);
	return {
		id: r.id,
		exec: (/** @type {string} */ path) => {
			const match = pattern.exec(path);
			if (!match) return undefined;
			return exec(match, r.params, matchers);
		},
		layouts: r.layouts,
		errors: r.errors,
		page: r.page
	};
});

/** @type {Record<string, (param: string) => boolean>} */
const matchers = {};
for (const [name, mod] of Object.entries(manifest.matchers)) {
	matchers[name] = /** @type {any} */ (mod).match;
}

set_matcher(async (pathname) => {
	let target = pathname;
	if (typeof manifest.hooks.reroute === 'function') {
		const rerouted = await manifest.hooks.reroute({ url: new URL(pathname, location.origin) });
		if (typeof rerouted === 'string') target = rerouted;
	}
	for (const route of routes) {
		const params = route.exec(target);
		if (params) return { id: route.id, params };
	}
	return null;
});

const server_load_nodes = new Set(manifest.server_loads);

/** @type {Map<number, Promise<LoadedNode>>} */
const node_cache = new Map();

/** @param {number} index */
function load_node(index) {
	let p = node_cache.get(index);
	if (!p) {
		p = manifest.nodes[index]();
		node_cache.set(index, p);
	}
	return p;
}

/** @type {NavigationState} */
let current = {
	url: new URL(location.href),
	route: null,
	params: {},
	branch: [],
	error: null,
	status: 200
};

/** @type {{ id: string, promise: Promise<any> } | null} */
let load_cache = null;
/** @type {any} */
let root = null;
let started = false;
let hydrated = false;
let hydrate_mode = true;
let force_invalidation = false;
/** @type {Set<string | ((url: URL) => boolean)>} */
const invalidated = new Set();
/** @type {Promise<void> | null} */
let pending_invalidate = null;
let current_history_index = 0;
let current_navigation_index = 0;
/** @type {{ abort: () => void, fulfil: (v: any) => void, reject: (e: any) => void } | null} */
let active_navigation = null;
let token = {};
let autoscroll = true;
let is_navigating = false;
/** Detects an error page that throws while it renders. */
let handling_error = false;

/** @type {Set<(nav: any) => void>} */
export const before_navigate_callbacks = new Set();
/** @type {Set<(nav: any) => any>} */
export const on_navigate_callbacks = new Set();
/** @type {Set<(nav: any) => void>} */
export const after_navigate_callbacks = new Set();

/** @type {Record<number, { x: number, y: number }>} */
let scroll_positions = read_session(SCROLL_KEY, {});
/** @type {Record<number, any>} */
let snapshots = read_session(SNAPSHOT_KEY, {});

/** @param {string} key @param {any} fallback */
function read_session(key, fallback) {
	try {
		return JSON.parse(sessionStorage[key] ?? 'null') ?? fallback;
	} catch {
		return fallback;
	}
}

/** @param {string} key @param {any} value */
function write_session(key, value) {
	try {
		sessionStorage[key] = JSON.stringify(value);
	} catch {
		// Without storage, only scroll and snapshot restoration are lost.
	}
}

/**
 * @typedef {{
 *   node_ids: number[],
 *   data: (ServerNode)[],
 *   form: any,
 *   error: App.Error | null,
 *   status: number,
 *   params: Record<string, string>,
 *   route: { id: string | null },
 *   fetched: any[],
 *   env: Record<string, string>,
 *   ssr: boolean,
 *   remote?: Record<string, any>,
 *   remote_form?: { id: string, result: any } | null,
 *   paths?: { base: string, assets: string },
 * }} StartPayload
 */

/**
 * @param {HTMLElement} target
 * @param {StartPayload} payload
 */
export async function start(target, payload) {
	if (payload.paths) {
		// A proxy can mount the app under a prefix, so the page says where the root is.
		const absolute = (/** @type {string} */ rel) => new URL(`${rel || '.'}/`, location.href).pathname.replace(/\/$/, '');
		set_paths({ base: absolute(payload.paths.base), assets: absolute(payload.paths.assets) });
	}
	/** @type {any} */ (globalThis).__svelterust_env = payload.env;
	/** @type {any} */ (globalThis).__svelterust_remote = payload.remote ?? {};
	/** @type {any} */ (globalThis).__svelterust_remote_form = payload.remote_form ?? null;
	init_fetch_cache(payload.fetched);
	root_props.on_error = on_render_error;
	if (manifest.hooks.init) await manifest.hooks.init();

	current_history_index = history.state?.[HISTORY_INDEX] ?? Date.now();
	current_navigation_index = history.state?.[NAVIGATION_INDEX] ?? Date.now();
	if (!history.state?.[HISTORY_INDEX]) {
		history.replaceState(
			{ ...history.state, [HISTORY_INDEX]: current_history_index, [NAVIGATION_INDEX]: current_navigation_index },
			''
		);
	}
	const scroll = scroll_positions[current_history_index];
	if (scroll) {
		history.scrollRestoration = 'manual';
		scrollTo(scroll.x, scroll.y);
	}

	const url = new URL(location.href);
	const route_id = payload.route.id;
	const route = routes.find((r) => r.id === route_id) ?? null;

	try {
		if (!payload.ssr) {
			hydrate_mode = false;
			await navigate_to_url(url, { type: 'enter', replace_state: true, hydrating: target });
		} else {
			const branch_promises = payload.node_ids.map(async (index, i) => {
				const server = payload.data[i];
				return load_branch_node({
					index,
					url,
					params: payload.params,
					route_id,
					server,
					parent: async () => {
						/** @type {Record<string, any>} */
						const merged = {};
						for (let j = 0; j < i; j++) Object.assign(merged, (await branch_promises[j])?.data);
						return merged;
					},
					previous: null,
					parent_changed: true,
					hydrating: true
				});
			});
			const branch = await Promise.all(branch_promises);
			const state = {
				url,
				route,
				params: payload.params,
				branch,
				error: payload.error,
				status: payload.status
			};
			initialize(target, state, decode(payload.form));
		}
	} catch (e) {
		if (e instanceof Redirect) {
			location.href = new URL(e.location, location.href).href;
			return;
		}
		const error = await handle_error(e, { url, params: payload.params, route: { id: route_id } });
		await render_error_page({ url, route, params: payload.params, status: status_of(e), error, hydrating: target });
	}
	started = true;
	setup_listeners();
	poll_version();
	if (manifest.service_worker && !import.meta.env.DEV && 'serviceWorker' in navigator) {
		navigator.serviceWorker.register(`${base}/service-worker.js`).catch((e) => console.error('service worker registration failed', e));
	}
	await tick();
	/** @type {any} */ (globalThis).__svelterust_started = true;
	after_navigate_callbacks.forEach((fn) =>
		fn({
			from: null,
			to: navigation_target(current),
			type: 'enter',
			willUnload: false,
			complete: Promise.resolve()
		})
	);
}

/** @param {any} e */
function status_of(e) {
	return e instanceof HttpError ? e.status : 500;
}

/**
 * @param {HTMLElement} target
 * @param {NavigationState} state
 * @param {any} form
 */
function initialize(target, state, form) {
	current = state;
	const props = branch_props(state.branch, form);
	update_page_state(state, form);
	Object.assign(root_props, props);
	const restore = snapshots[current_history_index];
	root = hydrate_mode ? hydrate(Root, { target, props: root_props, recover: true }) : mount(Root, { target, props: root_props });
	hydrated = true;
	if (restore) tick().then(() => restore_snapshot(restore));
}

/** @param {(BranchNode | null)[]} branch @param {any} form */
function branch_props(branch, form) {
	const nodes = /** @type {BranchNode[]} */ (branch.filter(Boolean));
	return {
		components: nodes.map((n) => n.loaded.component),
		data: nodes.map((n) => n.data),
		form,
		params: current.params,
		announce: true
	};
}

/** @param {NavigationState} state @param {any} form @param {App.PageState} [page_state] */
function update_page_state(state, form, page_state = history.state?.[PAGE_STATE] ?? {}) {
	const nodes = state.branch.filter(Boolean);
	client_page.url = state.url;
	client_page.params = state.params;
	client_page.route = { id: state.route?.id ?? null };
	client_page.status = state.status;
	client_page.error = state.error;
	client_page.data = /** @type {BranchNode} */ (nodes[nodes.length - 1])?.data ?? {};
	client_page.form = form;
	client_page.state = page_state;
}

/**
 * @param {{
 *   index: number,
 *   url: URL,
 *   params: Record<string, string>,
 *   route_id: string | null,
 *   server: ServerNode,
 *   parent: () => Promise<Record<string, any>>,
 *   previous: BranchNode | null,
 *   parent_changed: boolean,
 *   hydrating?: boolean,
 * }} options
 * @returns {Promise<BranchNode>}
 */
async function load_branch_node({ index, url, params, route_id, server, parent, previous, parent_changed }) {
	const loaded = await load_node(index);
	if (server?.type === 'error') throw new HttpError(server.status, server.error);

	const server_data =
		server?.type === 'data'
			? decode(revive_streams(server.data, stream_promise))
			: server?.type === 'skip'
				? previous?.server_data ?? null
				: null;
	const server_changed = server?.type === 'data';
	const server_uses =
		server?.type === 'data' ? parse_server_uses(server.uses) : server?.type === 'skip' ? previous?.server_uses ?? empty_uses() : empty_uses();

	const load = loaded.universal?.load;
	if (!load) {
		const parent_data = await parent();
		return {
			index,
			loaded,
			server,
			server_data,
			server_uses,
			universal_data: null,
			uses: empty_uses(),
			data: { ...parent_data, ...(server_data ?? {}) }
		};
	}

	if (previous && previous.index === index && !server_changed && !universal_invalid(previous, url, params, route_id, parent_changed)) {
		const parent_data = await parent();
		return { ...previous, data: { ...parent_data, ...(previous.universal_data ?? {}) } };
	}

	const uses = empty_uses();
	/** @type {Record<string, string>} */
	const ignored_headers = {};
	const universal_data = await run_universal_load({
		load,
		url,
		params,
		route: { id: route_id },
		data: server_data,
		parent,
		fetch: (input, init) => {
			const req = input instanceof Request ? input : new Request(new URL(String(input), url), init);
			uses.dependencies.add(req.url);
			return cached_fetch(req);
		},
		set_headers: (h) => Object.assign(ignored_headers, h),
		uses
	});
	const parent_data = await parent();
	return {
		index,
		loaded,
		server,
		server_data,
		server_uses,
		universal_data,
		uses,
		data: { ...parent_data, ...(universal_data ?? {}) }
	};
}

/**
 * @param {BranchNode} previous
 * @param {URL} url
 * @param {Record<string, string>} params
 * @param {string | null} route_id
 * @param {boolean} parent_changed
 */
function universal_invalid(previous, url, params, route_id, parent_changed) {
	return uses_invalid(previous.uses, url, params, route_id, parent_changed);
}

/**
 * @param {Uses} uses
 * @param {URL} url
 * @param {Record<string, string>} params
 * @param {string | null} route_id
 * @param {boolean} parent_changed
 */
function uses_invalid(uses, url, params, route_id, parent_changed) {
	if (force_invalidation) return true;
	if (uses.parent && parent_changed) return true;
	if (uses.route && route_id !== current.route?.id) return true;
	if (uses.url && url.href !== current.url.href) return true;
	for (const name of uses.search_params) {
		if (url.searchParams.getAll(name).join('\0') !== current.url.searchParams.getAll(name).join('\0')) return true;
	}
	for (const name of uses.params) {
		if (params[name] !== current.params[name]) return true;
	}
	for (const dep of uses.dependencies) {
		for (const inv of invalidated) {
			if (typeof inv === 'function' ? inv(new URL(dep)) : inv === dep) return true;
		}
	}
	return false;
}

/** @param {Record<string, any>} raw @returns {Uses} */
function parse_server_uses(raw) {
	return {
		dependencies: new Set(raw?.dependencies ?? []),
		params: new Set(raw?.params ?? []),
		parent: !!raw?.parent,
		route: !!raw?.route,
		url: !!raw?.url,
		search_params: new Set(raw?.search_params ?? [])
	};
}

/** @param {URL} url */
function get_route(url) {
	let path = url.pathname;
	if (base && path.startsWith(base)) path = path.slice(base.length) || '/';
	else if (base) return null;
	try {
		path = decode_pathname(path);
	} catch {
		return null;
	}
	for (const route of routes) {
		const params = route.exec(path);
		if (params && route.page !== null) return { route, params };
	}
	return null;
}

/** @param {string} pathname */
function decode_pathname(pathname) {
	return pathname
		.split('%25')
		.map((s) => decodeURI(s))
		.join('%25');
}

/**
 * @param {URL} url
 * @param {{ invalidating?: boolean }} [options]
 * @returns {Promise<
 *   | { type: 'loaded', state: NavigationState, form?: any }
 *   | { type: 'redirect', location: string }
 *   | { type: 'external' }
 * >}
 */
async function load_url(url, { invalidating = false } = {}) {
	const rerouted = await reroute(url);
	const found = get_route(rerouted);
	if (!found) return { type: 'external' };
	const { route, params } = found;
	const chain = [...route.layouts, route.page];
	const previous_branch = current.branch;

	const loaders = chain.map((index) => (index === null ? null : load_node(index)));
	loaders.forEach((p) => p?.catch(() => {}));

	/** @type {ServerNode[] | null} */
	let server_nodes = null;
	const has_server = chain.some((index) => index !== null && server_load_nodes.has(index));
	if (has_server) {
		let parent_changed = false;
		const flags = chain.map((index, i) => {
			if (index === null || !server_load_nodes.has(index)) return false;
			const prev = find_previous(previous_branch, index);
			const invalid =
				!prev ||
				(prev.server?.type !== 'data' && prev.server?.type !== 'skip') ||
				uses_invalid(prev.server_uses, url, params, route.id, parent_changed);
			if (invalid) parent_changed = true;
			return invalid;
		});
		if (flags.some(Boolean)) {
			const res = await fetch_server_data(url, flags);
			if (res.type === 'redirect') return res;
			server_nodes = res.nodes;
		} else {
			server_nodes = flags.map(() => ({ type: 'skip' }));
		}
	}

	/** @type {Promise<BranchNode | null>[]} */
	const branch_promises = [];
	let parent_changed = false;
	for (let i = 0; i < chain.length; i++) {
		const index = chain[i];
		if (index === null) {
			branch_promises.push(Promise.resolve(null));
			continue;
		}
		const server = server_nodes?.[i] ?? null;
		const previous = find_previous(previous_branch, index);
		const changed = !previous || server?.type === 'data' || parent_changed;
		if (changed) parent_changed = true;
		const position = i;
		branch_promises.push(
			load_branch_node({
				index,
				url,
				params,
				route_id: route.id,
				server,
				previous: previous ?? null,
				parent_changed: changed,
				parent: async () => {
					/** @type {Record<string, any>} */
					const merged = {};
					for (let j = 0; j < position; j++) Object.assign(merged, (await branch_promises[j])?.data);
					return merged;
				}
			})
		);
	}
	branch_promises.forEach((p) => p.catch(() => {}));

	/** @type {(BranchNode | null)[]} */
	const branch = [];
	for (let i = 0; i < branch_promises.length; i++) {
		try {
			branch.push(await branch_promises[i]);
		} catch (e) {
			if (e instanceof Redirect) return { type: 'redirect', location: e.location };
			const status = status_of(e);
			const error =
				e instanceof HttpError ? e.body : await handle_error(e, { url, params, route: { id: route.id } });
			const error_state = await load_error_state({ url, route, params, status, error, failed: i, branch });
			if (!error_state) return { type: 'external' };
			return { type: 'loaded', state: error_state };
		}
	}

	return {
		type: 'loaded',
		state: { url, route, params, branch, error: null, status: 200 }
	};
}

/** @param {(BranchNode | null)[]} branch @param {number} index */
function find_previous(branch, index) {
	return branch.find((b) => b?.index === index) ?? null;
}

/** @param {URL} url @param {boolean[]} flags */
async function fetch_server_data(url, flags) {
	const res = await native_fetch(data_url(url, flags.map((f) => (f ? '1' : '0')).join('')).href, {
		headers: { accept: 'application/json' }
	});
	if (!res.ok) {
		let body;
		try {
			body = await res.json();
		} catch {
			body = { message: res.statusText || `Error: ${res.status}` };
		}
		throw new HttpError(res.status, body?.error ?? body);
	}
	const json = res.headers.get('content-type')?.startsWith('text/sveltekit-data')
		? await read_streamed_data(res)
		: await res.json();
	if (json.type === 'redirect') return { type: /** @type {const} */ ('redirect'), location: json.location };
	/** @type {ServerNode[]} */
	const nodes = json.nodes.map((/** @type {any} */ n) => {
		if (n === null) return null;
		if (n.type === 'data') {
			n.uses = n.uses ?? {};
			return n;
		}
		return n;
	});
	return { type: /** @type {const} */ ('data'), nodes };
}

/**
 * Values can arrive before or after the promise is created.
 *
 * @param {number} id
 */
function stream_promise(id) {
	const registry = stream_registry();
	return new Promise((resolve, reject) => {
		/** @param {{ data?: any, error?: any }} chunk */
		const settle = (chunk) => ('error' in chunk ? reject(chunk.error) : resolve(chunk.data));
		if (id in registry.r) {
			settle(registry.r[id]);
			delete registry.r[id];
		} else {
			registry.w[id] = settle;
		}
	});
}

function stream_registry() {
	/** @type {any} */
	const g = globalThis;
	g.__svelterust ??= {
		r: {},
		w: {},
		/** @param {number} id @param {any} v */
		resolve(id, v) {
			const w = this.w[id];
			if (w) {
				delete this.w[id];
				w(v);
			} else this.r[id] = v;
		}
	};
	return g.__svelterust;
}

/**
 * The first line is the data. Later lines resolve streamed values.
 *
 * @param {Response} res
 */
async function read_streamed_data(res) {
	const reader = /** @type {ReadableStream<Uint8Array>} */ (res.body).getReader();
	const decoder = new TextDecoder();
	let buffer = '';
	const registry = stream_registry();
	const next_line = async () => {
		while (true) {
			const newline = buffer.indexOf('\n');
			if (newline !== -1) {
				const line = buffer.slice(0, newline);
				buffer = buffer.slice(newline + 1);
				return line;
			}
			const { done, value } = await reader.read();
			if (done) {
				const rest = buffer;
				buffer = '';
				return rest || null;
			}
			buffer += decoder.decode(value, { stream: true });
		}
	};
	const first = await next_line();
	const data = JSON.parse(/** @type {string} */ (first));
	(async () => {
		for (let line = await next_line(); line !== null; line = await next_line()) {
			if (!line) continue;
			const chunk = JSON.parse(line);
			registry.resolve(chunk.id, chunk);
		}
	})();
	return data;
}

/**
 * @param {{
 *   url: URL,
 *   route: ClientRoute,
 *   params: Record<string, string>,
 *   status: number,
 *   error: App.Error,
 *   failed: number,
 *   branch: (BranchNode | null)[],
 * }} options
 * @returns {Promise<NavigationState | null>}
 */
async function load_error_state({ url, route, params, status, error, failed, branch }) {
	const levels = route.layouts.length;
	let level = failed >= levels ? levels - 1 : failed - 1;
	while (level >= 0 && route.errors[level] === null) level--;
	if (level < 0) return null;
	/** @type {(BranchNode | null)[]} */
	const out = [];
	for (let i = 0; i <= level; i++) {
		const node = branch[i];
		if (route.layouts[i] !== null) {
			if (!node) return null;
			out.push(node);
		}
	}
	const error_index = /** @type {number} */ (route.errors[level]);
	const loaded = await load_node(error_index);
	const parent_data = Object.assign({}, ...out.map((n) => n?.data));
	out.push({
		index: error_index,
		loaded,
		server: null,
		server_data: null,
		server_uses: empty_uses(),
		universal_data: null,
		uses: empty_uses(),
		data: parent_data
	});
	return { url, route, params, branch: out, error, status };
}

/**
 * @param {{
 *   url: URL,
 *   route: ClientRoute | null,
 *   params: Record<string, string>,
 *   status: number,
 *   error: App.Error,
 *   hydrating?: HTMLElement,
 * }} options
 */
async function render_error_page({ url, route, params, status, error, hydrating }) {
	const root_layout = await load_node(0);
	const root_error = await load_node(1);
	/** @type {(BranchNode | null)[]} */
	let branch;
	try {
		const server = server_load_nodes.has(0) ? (await fetch_server_data(url, [true])).nodes?.[0] ?? null : null;
		const layout = await load_branch_node({
			index: 0,
			url,
			params,
			route_id: route?.id ?? null,
			server: /** @type {ServerNode} */ (server),
			parent: async () => ({}),
			previous: null,
			parent_changed: true
		});
		branch = [
			layout,
			{
				index: 1,
				loaded: root_error,
				server: null,
				server_data: null,
				server_uses: empty_uses(),
				universal_data: null,
				uses: empty_uses(),
				data: layout.data
			}
		];
	} catch {
		if (!hydrating) {
			location.href = url.href;
			return;
		}
		// This document is already the server's answer, so reloading would loop.
		const bare = { server: null, server_data: null, server_uses: empty_uses(), universal_data: null, uses: empty_uses(), data: {} };
		branch = [
			{ index: 0, loaded: root_layout, ...bare },
			{ index: 1, loaded: root_error, ...bare }
		];
	}
	const state = { url, route, params, branch, error, status };
	if (hydrating) {
		initialize(hydrating, state, null);
	} else {
		apply_state(state, null);
	}
}

/** @param {NavigationState} state @param {any} form */
function apply_state(state, form) {
	current = state;
	update_page_state(state, form);
	Object.assign(root_props, branch_props(state.branch, form));
}

/**
 * Without this, a render error during a navigation leaves the old page on screen at the new URL.
 *
 * @param {unknown} error
 * @param {() => void} reset
 */
async function on_render_error(error, reset) {
	// The error page itself failed, so the server renders the page.
	if (handling_error) {
		location.reload();
		return;
	}
	handling_error = true;
	const url = current.url;
	const status = status_of(error);
	const app_error =
		error instanceof HttpError
			? error.body
			: await handle_error(error, { url, params: current.params, route: { id: current.route?.id ?? null } });
	const route = current.route;
	const state = route
		? await load_error_state({ url, route, params: current.params, status, error: app_error, failed: route.layouts.length, branch: current.branch })
		: null;
	if (state) {
		apply_state(state, null);
		await tick();
		reset();
	} else {
		location.reload();
	}
}

/** @param {URL} url */
async function reroute(url) {
	const hook = manifest.hooks.reroute;
	if (!hook) return url;
	const result = await hook({ url: new URL(url), fetch: native_fetch });
	if (typeof result !== 'string') return url;
	const out = new URL(url);
	out.pathname = result;
	return out;
}

/**
 * @param {unknown} error
 * @param {{ url: URL, params: Record<string, string>, route: { id: string | null } }} event
 * @returns {Promise<App.Error>}
 */
async function handle_error(error, event) {
	if (error instanceof HttpError) return error.body;
	if (import.meta.env.DEV) console.error(error);
	const status = 500;
	const message = 'Internal Error';
	const handled = await manifest.hooks.handleError?.({ error, event, status, message });
	return handled ?? { message };
}

/** @param {NavigationState} state */
function navigation_target(state) {
	return {
		params: state.params,
		route: { id: state.route?.id ?? null },
		url: state.url
	};
}

/**
 * @param {URL} url
 * @param {{
 *   type: 'enter' | 'form' | 'link' | 'goto' | 'popstate',
 *   replace_state?: boolean,
 *   no_scroll?: boolean,
 *   keep_focus?: boolean,
 *   state?: App.PageState,
 *   delta?: number,
 *   popped?: { history_index: number, navigation_index: number },
 *   hydrating?: HTMLElement,
 *   form?: any,
 *   accept?: () => void,
 *   block?: () => void,
 *   invalidate_all?: boolean,
 *   event?: Event,
 * }} options
 */
async function navigate_to_url(url, options) {
	const { type, replace_state = false, no_scroll = false, keep_focus = false, state = {}, delta = 0 } = options;
	const from = started ? navigation_target(current) : null;
	const intent = get_route(url);
	const to = intent ? { params: intent.params, route: { id: intent.route.id }, url } : { params: {}, route: { id: null }, url };

	if (started && !options.hydrating) {
		let cancelled = false;
		const nav = {
			from,
			to,
			type,
			willUnload: !intent,
			delta,
			complete: Promise.resolve(),
			cancel: () => {
				cancelled = true;
			}
		};
		before_navigate_callbacks.forEach((fn) => fn(nav));
		if (cancelled) {
			options.block?.();
			return;
		}
	}
	options.accept?.();

	if (!intent && !options.hydrating) {
		location.href = url.href;
		return new Promise(() => {});
	}

	if (started) capture_snapshot(current_history_index);
	update_scroll_positions(current_history_index);

	const nav_token = (token = {});
	is_navigating = true;
	handling_error = false;
	/** @type {(v?: any) => void} */
	let fulfil = () => {};
	/** @type {(e: any) => void} */
	let reject = () => {};
	const complete = new Promise((f, r) => {
		fulfil = f;
		reject = r;
	});
	complete.catch(() => {});
	active_navigation?.abort();
	active_navigation = { abort: () => reject(new Error('navigation aborted')), fulfil, reject };

	if (started && !options.hydrating) {
		client_navigating.from = from;
		client_navigating.to = to;
		client_navigating.type = type;
		client_navigating.willUnload = false;
		client_navigating.delta = delta;
		client_navigating.complete = complete;
	}

	let result;
	try {
		result = load_cache?.id === url.href && !options.invalidate_all ? await load_cache.promise : await load_url(url);
	} catch (e) {
		const status = status_of(e);
		const error = e instanceof HttpError ? e.body : await handle_error(e, { url, params: to.params, route: to.route });
		if (nav_token !== token) return;
		await render_error_page({
			url,
			route: intent?.route ?? null,
			params: to.params,
			status,
			error,
			hydrating: options.hydrating
		});
		finish_navigation();
		return;
	} finally {
		load_cache = null;
	}

	if (nav_token !== token) return;
	if (result.type === 'redirect') {
		finish_navigation();
		return goto_internal(new URL(result.location, url).href, { replaceState: true }, (redirect_count += 1));
	}
	if (result.type === 'external') {
		location.href = url.href;
		return new Promise(() => {});
	}
	redirect_count = 0;

	if (popped_handled(options)) {
		current_history_index = options.popped.history_index;
		current_navigation_index = options.popped.navigation_index;
	} else if (!options.hydrating) {
		const change = replace_state ? 0 : 1;
		const entry = {
			[HISTORY_INDEX]: (current_history_index += change),
			[NAVIGATION_INDEX]: (current_navigation_index += change),
			[PAGE_STATE]: state
		};
		if (change) delete snapshots[current_history_index];
		(replace_state ? history.replaceState : history.pushState).call(history, entry, '', url);
	}

	const navigation = {
		from,
		to: navigation_target(result.state),
		type,
		willUnload: false,
		delta,
		complete
	};
	/** @type {(() => void)[]} */
	const after_callbacks = [];
	const on_navigate_results = await Promise.all(
		[...on_navigate_callbacks].map((fn) => fn(navigation))
	);
	for (const r of on_navigate_results) if (typeof r === 'function') after_callbacks.push(r);

	if (options.hydrating) {
		initialize(options.hydrating, result.state, options.form ?? null);
	} else {
		apply_state(result.state, options.form ?? null);
		client_page.state = options.popped ? (history.state?.[PAGE_STATE] ?? {}) : state;
	}

	await tick();

	const restore = popped_handled(options) ? snapshots[current_history_index] : null;
	if (restore) restore_snapshot(restore);

	const scroll = popped_handled(options) ? scroll_positions[current_history_index] : null;
	if (autoscroll && !options.hydrating) {
		if (scroll) {
			scrollTo(scroll.x, scroll.y);
		} else if (!no_scroll) {
			const deep_linked = url.hash && document.getElementById(decodeURIComponent(url.hash.slice(1)));
			if (deep_linked) deep_linked.scrollIntoView();
			else scrollTo(0, 0);
		}
	}
	autoscroll = true;

	if (!keep_focus && !options.hydrating) reset_focus(url);

	finish_navigation();
	fulfil(undefined);
	after_callbacks.forEach((fn) => fn());
	after_navigate_callbacks.forEach((fn) => fn(navigation));
}

/** @param {any} options @returns {options is { popped: { history_index: number, navigation_index: number } }} */
function popped_handled(options) {
	return !!options.popped;
}

let redirect_count = 0;

function finish_navigation() {
	is_navigating = false;
	active_navigation = null;
	client_navigating.from = null;
	client_navigating.to = null;
	client_navigating.type = null;
	client_navigating.willUnload = null;
	client_navigating.delta = null;
	client_navigating.complete = null;
}

/** @param {URL} url */
function reset_focus(url) {
	const autofocus = document.querySelector('[autofocus]');
	if (autofocus instanceof HTMLElement) {
		autofocus.focus();
		return;
	}
	const target = url.hash && document.getElementById(decodeURIComponent(url.hash.slice(1)));
	if (target instanceof HTMLElement) {
		if (!target.hasAttribute('tabindex')) target.setAttribute('tabindex', '-1');
		target.focus({ preventScroll: true });
		return;
	}
	const root = document.body;
	const tabindex = root.getAttribute('tabindex');
	root.tabIndex = -1;
	root.focus({ preventScroll: true });
	if (tabindex !== null) root.setAttribute('tabindex', tabindex);
	else root.removeAttribute('tabindex');
	getSelection()?.removeAllRanges();
}

/** @param {number} index */
function capture_snapshot(index) {
	const captured = root_props.instances.map((instance) => instance?.snapshot?.capture());
	if (captured.some((c) => c !== undefined)) snapshots[index] = captured;
}

/** @param {any[]} values */
function restore_snapshot(values) {
	root_props.instances.forEach((instance, i) => {
		const value = values[i];
		if (value !== undefined) instance?.snapshot?.restore(value);
	});
}

/** @param {number} index */
function update_scroll_positions(index) {
	scroll_positions[index] = { x: scrollX, y: scrollY };
}

/**
 * @param {string | URL} href
 * @param {{ replace?: boolean, replaceState?: boolean, noScroll?: boolean, keepFocus?: boolean, invalidateAll?: boolean, invalidate?: (string | URL | ((url: URL) => boolean))[], state?: App.PageState }} [opts]
 * @param {number} [redirects]
 */
async function goto_internal(href, opts = {}, redirects = 0) {
	if (redirects > 20) throw new Error('Too many redirects');
	const url = new URL(href, location.href);
	if (url.origin !== location.origin) {
		throw new Error('Cannot use goto() with an external URL. Use window.location = "..." instead');
	}
	if (opts.invalidateAll) force_invalidation = true;
	for (const dep of opts.invalidate ?? []) {
		invalidated.add(typeof dep === 'function' ? dep : new URL(dep, location.href).href);
	}
	try {
		await navigate_to_url(url, {
			type: 'goto',
			replace_state: opts.replace ?? opts.replaceState,
			no_scroll: opts.noScroll,
			keep_focus: opts.keepFocus,
			state: opts.state,
			invalidate_all: opts.invalidateAll
		});
	} finally {
		force_invalidation = false;
		invalidated.clear();
	}
}

export const goto = (/** @type {any} */ href, /** @type {any} */ opts) => goto_internal(href, opts);

/** @param {string | URL | ((url: URL) => boolean)} resource */
export function invalidate(resource) {
	if (typeof resource === 'function') invalidated.add(resource);
	else invalidated.add(new URL(resource, location.href).href);
	return schedule_invalidate();
}

export function invalidateAll() {
	force_invalidation = true;
	return schedule_invalidate();
}

/** @param {{ includeLoadFunctions?: boolean }} [opts] */
export async function refreshAll({ includeLoadFunctions = true } = {}) {
	await Promise.all([
		/** @type {any} */ (globalThis).__svelterust_refresh_queries?.(),
		includeLoadFunctions ? invalidateAll() : undefined
	]);
}

function schedule_invalidate() {
	if (!pending_invalidate) {
		pending_invalidate = Promise.resolve().then(async () => {
			pending_invalidate = null;
			const url = new URL(location.href);
			try {
				const result = await load_url(url, { invalidating: true });
				if (result.type === 'redirect') {
					await goto_internal(new URL(result.location, url).href, { replaceState: true });
				} else if (result.type === 'loaded') {
					apply_state(result.state, client_page.form);
				} else {
					location.reload();
				}
			} finally {
				force_invalidation = false;
				invalidated.clear();
			}
		});
	}
	return pending_invalidate;
}

/** @param {string} href */
export async function preloadData(href) {
	const url = new URL(href, location.href);
	const intent = get_route(url);
	if (!intent) throw new Error(`Attempted to preload a URL that does not belong to this app: ${url}`);
	const promise = load_url(url);
	load_cache = { id: url.href, promise };
	const result = await promise;
	if (result.type === 'loaded') {
		const nodes = result.state.branch.filter(Boolean);
		return { type: 'loaded', status: result.state.status, data: /** @type {BranchNode} */ (nodes.at(-1))?.data ?? {} };
	}
	return { type: 'redirect', location: /** @type {any} */ (result).location };
}

/** @param {string} pathname */
export async function preloadCode(pathname) {
	const url = new URL(pathname, location.href);
	const intent = get_route(url);
	if (!intent) throw new Error(`Attempted to preload a URL that does not belong to this app: ${url}`);
	await Promise.all([...intent.route.layouts, intent.route.page].map((i) => (i === null ? null : load_node(i))));
}

/** @param {string | URL} href @param {App.PageState} state */
export function pushState(href, state) {
	const url = new URL(href || location.href, location.href);
	capture_snapshot(current_history_index);
	update_scroll_positions(current_history_index);
	const entry = {
		[HISTORY_INDEX]: (current_history_index += 1),
		[NAVIGATION_INDEX]: current_navigation_index,
		[PAGE_STATE]: state
	};
	history.pushState(entry, '', url);
	client_page.state = state;
	client_page.url = url;
	current = { ...current, url };
}

/** @param {string | URL} href @param {App.PageState} state */
export function replaceState(href, state) {
	const url = new URL(href || location.href, location.href);
	const entry = {
		[HISTORY_INDEX]: current_history_index,
		[NAVIGATION_INDEX]: current_navigation_index,
		[PAGE_STATE]: state
	};
	history.replaceState(entry, '', url);
	client_page.state = state;
	client_page.url = url;
	current = { ...current, url };
}

export function disableScrollHandling() {
	if (!is_navigating && started) {
		throw new Error('Can only disable scroll handling during navigation');
	}
	autoscroll = false;
}

/**
 * @param {{ type: 'success' | 'failure', status: number, data?: any } | { type: 'redirect', status: number, location: string } | { type: 'error', status?: number, error: any }} result
 */
export async function applyAction(result) {
	if (result.type === 'error') {
		const url = new URL(location.href);
		const status = result.status ?? 500;
		const error =
			result.error instanceof HttpError
				? result.error.body
				: result.error?.message !== undefined
					? result.error
					: await handle_error(result.error, { url, params: current.params, route: { id: current.route?.id ?? null } });
		const route = current.route;
		if (route) {
			const levels = route.layouts.length;
			const state = await load_error_state({
				url,
				route,
				params: current.params,
				status,
				error,
				failed: levels,
				branch: current.branch
			});
			if (state) {
				apply_state(state, null);
				await tick();
				return;
			}
		}
		await render_error_page({ url, route, params: current.params, status, error });
	} else if (result.type === 'redirect') {
		await goto_internal(result.location, { invalidateAll: true });
	} else {
		client_page.form = result.data;
		client_page.status = result.status;
		root_props.form = result.data;
		await tick();
	}
}

/** @param {Element} element @param {string} name */
function link_option(element, name) {
	/** @type {Element | null} */
	let el = element;
	while (el && el !== document.documentElement) {
		const value = el.getAttribute(`data-sveltekit-${name}`);
		if (value !== null) return value === 'off' ? null : value;
		el = el.parentElement;
	}
	return null;
}

/** @param {Element} el */
function link_options(el) {
	return {
		reload: link_option(el, 'reload') !== null,
		noscroll: link_option(el, 'noscroll') !== null,
		keepfocus: link_option(el, 'keepfocus') !== null,
		replacestate: link_option(el, 'replacestate') !== null,
		preload_data: link_option(el, 'preload-data'),
		preload_code: link_option(el, 'preload-code')
	};
}

/** @param {EventTarget | null} target */
function find_anchor(target) {
	/** @type {any} */
	let el = target;
	while (el && el.nodeName?.toUpperCase() !== 'A') el = el.parentNode;
	return /** @type {HTMLAnchorElement | SVGAElement | null} */ (el);
}

/** @param {HTMLAnchorElement | SVGAElement} a */
function anchor_url(a) {
	const href = a instanceof SVGAElement ? a.href.baseVal : a.href;
	try {
		return new URL(href, document.baseURI);
	} catch {
		return null;
	}
}

/** @param {URL} url */
function is_external(url) {
	return url.origin !== location.origin || (base && !url.pathname.startsWith(base));
}

/** @type {Set<string>} */
const preloaded = new Set();

/** @param {Element} el @param {'hover' | 'tap' | 'viewport' | 'eager'} trigger */
function maybe_preload(el, trigger) {
	const a = find_anchor(el);
	if (!a) return;
	const url = anchor_url(a);
	if (!url || is_external(url)) return;
	const opts = link_options(a);
	if (opts.reload) return;
	const ranks = { off: 0, eager: 1, viewport: 2, hover: 3, tap: 4 };
	const rank = (/** @type {string | null} */ v) => (v ? (/** @type {any} */ (ranks))[v] ?? 0 : 0);
	const data_rank = rank(opts.preload_data);
	const code_rank = rank(opts.preload_code);
	const want = ranks[trigger];
	if (data_rank && data_rank <= want) {
		if (!preloaded.has(url.href) && get_route(url)) {
			preloaded.add(url.href);
			setTimeout(() => preloaded.delete(url.href), 10_000);
			preloadData(url.href).catch(() => {});
		}
	} else if (code_rank && code_rank <= want) {
		if (get_route(url)) preloadCode(url.pathname).catch(() => {});
	}
}

function setup_listeners() {
	history.scrollRestoration = 'manual';

	addEventListener('beforeunload', (e) => {
		let should_block = false;
		update_scroll_positions(current_history_index);
		if (!is_navigating) {
			const nav = {
				from: navigation_target(current),
				to: null,
				type: 'leave',
				willUnload: true,
				complete: Promise.resolve(),
				cancel: () => (should_block = true)
			};
			before_navigate_callbacks.forEach((fn) => fn(nav));
		}
		if (should_block) {
			e.preventDefault();
			e.returnValue = '';
		} else {
			history.scrollRestoration = 'auto';
		}
	});

	addEventListener('visibilitychange', () => {
		if (document.visibilityState === 'hidden') {
			capture_snapshot(current_history_index);
			update_scroll_positions(current_history_index);
			write_session(SCROLL_KEY, scroll_positions);
			write_session(SNAPSHOT_KEY, snapshots);
		}
	});

	/** @type {ReturnType<typeof setTimeout>} */
	let hover_timer;
	document.addEventListener('mousemove', (e) => {
		clearTimeout(hover_timer);
		hover_timer = setTimeout(() => maybe_preload(/** @type {Element} */ (e.target), 'hover'), 20);
	});
	document.addEventListener('touchstart', (e) => maybe_preload(/** @type {Element} */ (e.target), 'tap'), {
		passive: true
	});
	document.addEventListener('mousedown', (e) => maybe_preload(/** @type {Element} */ (e.target), 'tap'));

	const observer = new IntersectionObserver((entries) => {
		for (const entry of entries) {
			if (entry.isIntersecting) {
				maybe_preload(entry.target, 'viewport');
				observer.unobserve(entry.target);
			}
		}
	});
	const scan_links = () => {
		for (const a of document.querySelectorAll('a')) {
			const opts = link_options(a);
			if (opts.preload_data === 'eager' || opts.preload_code === 'eager') maybe_preload(a, 'eager');
			if (opts.preload_data === 'viewport' || opts.preload_code === 'viewport') observer.observe(a);
		}
	};
	after_navigate_callbacks.add(() => setTimeout(scan_links));

	document.addEventListener('click', async (event) => {
		if (event.button || event.which !== 1) return;
		if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
		if (event.defaultPrevented) return;
		const a = find_anchor(event.composedPath()[0]);
		if (!a) return;
		const url = anchor_url(a);
		if (!url) return;
		const target = a instanceof SVGAElement ? a.target.baseVal : a.target;
		if (target && target !== '_self') return;
		if (a.hasAttribute('download')) return;
		const rel = (a.getAttribute('rel') || '').split(/\s+/);
		if (rel.includes('external')) return;
		if (url.protocol !== location.protocol || is_external(url)) return;
		const opts = link_options(a);
		if (opts.reload) return;

		const [nonhash, hash] = url.href.split('#');
		const same_document = nonhash === location.href.split('#')[0];
		if (hash !== undefined && same_document) {
			const [, current_hash] = current.url.href.split('#');
			if (current_hash === hash) {
				event.preventDefault();
				if (hash === '' || (hash === 'top' && a.ownerDocument.getElementById('top') === null)) {
					scrollTo({ top: 0 });
				} else {
					const el = a.ownerDocument.getElementById(decodeURIComponent(hash));
					if (el) {
						el.scrollIntoView();
						el.focus();
					}
				}
				return;
			}
			update_scroll_positions(current_history_index);
			current = { ...current, url };
			client_page.url = url;
			event.preventDefault();
			history.pushState(
				{
					[HISTORY_INDEX]: (current_history_index += 1),
					[NAVIGATION_INDEX]: current_navigation_index,
					[PAGE_STATE]: client_page.state
				},
				'',
				url
			);
			const el = document.getElementById(decodeURIComponent(hash));
			if (el) el.scrollIntoView();
			else if (hash === '' || hash === 'top') scrollTo(0, 0);
			return;
		}

		event.preventDefault();
		await new Promise((f) => requestAnimationFrame(() => setTimeout(f, 0)));
		await navigate_to_url(url, {
			type: 'link',
			replace_state: opts.replacestate || url.href === location.href,
			no_scroll: opts.noscroll,
			keep_focus: opts.keepfocus,
			event
		});
	});

	document.addEventListener('submit', (event) => {
		if (event.defaultPrevented) return;
		const form = /** @type {HTMLFormElement} */ (HTMLFormElement.prototype.cloneNode.call(event.target));
		const submitter = /** @type {HTMLButtonElement | HTMLInputElement | null} */ (event.submitter);
		const method = (submitter?.formMethod || form.method).toLowerCase();
		if (method !== 'get') return;
		const action = new URL(
			(submitter?.hasAttribute('formaction') && submitter?.formAction) || form.action,
			location.href
		);
		if (is_external(action)) return;
		const event_form = /** @type {HTMLFormElement} */ (event.target);
		const opts = link_options(event_form);
		if (opts.reload) return;
		event.preventDefault();
		event.stopPropagation();
		const data = new FormData(event_form, submitter);
		action.search = new URLSearchParams(/** @type {any} */ (data)).toString();
		navigate_to_url(action, {
			type: 'form',
			replace_state: opts.replacestate || action.href === location.href,
			no_scroll: opts.noscroll,
			keep_focus: opts.keepfocus,
			event
		});
	});

	addEventListener('popstate', async (event) => {
		const state = event.state;
		if (state?.[HISTORY_INDEX] === undefined) return;
		const history_index = state[HISTORY_INDEX];
		if (history_index === current_history_index) return;
		const url = new URL(location.href);
		const delta = history_index - current_history_index;
		if (state[NAVIGATION_INDEX] === current_navigation_index) {
			update_scroll_positions(current_history_index);
			current_history_index = history_index;
			current = { ...current, url };
			client_page.url = url;
			client_page.state = state[PAGE_STATE] ?? {};
			const scroll = scroll_positions[history_index];
			if (scroll) scrollTo(scroll.x, scroll.y);
			return;
		}
		let blocked = false;
		await navigate_to_url(url, {
			type: 'popstate',
			delta,
			popped: { history_index, navigation_index: state[NAVIGATION_INDEX] },
			block: () => {
				blocked = true;
				history.go(-delta);
			}
		});
		void blocked;
	});

	addEventListener('hashchange', () => {
		if (location.href !== current.url.href) {
			const url = new URL(location.href);
			current = { ...current, url };
			client_page.url = url;
			history.replaceState(
				{
					...history.state,
					[HISTORY_INDEX]: ++current_history_index,
					[NAVIGATION_INDEX]: current_navigation_index
				},
				'',
				location.href
			);
		}
	});

	for (const link of document.querySelectorAll('link')) {
		if (link.rel === 'icon') link.href = link.href;
	}
	addEventListener('pageshow', (event) => {
		if (event.persisted) client_navigating.from = null;
	});
	scan_links();
}

async function poll_version() {
	const interval = manifest.version_poll_interval;
	client_updated.check = async () => {
		const res = await native_fetch(`${assets}/_app/version.json`, {
			headers: { pragma: 'no-cache', 'cache-control': 'no-cache' }
		});
		if (!res.ok) return false;
		const { version } = await res.json();
		const changed = version !== manifest.version;
		if (changed) client_updated.current = true;
		return changed;
	};
	if (interval) {
		const tick_version = async () => {
			if (await client_updated.check().catch(() => false)) return;
			setTimeout(tick_version, interval);
		};
		setTimeout(tick_version, interval);
	}
}

/** Used by hot replacement. */
export function remount() {
	if (root) unmount(root);
	const target = /** @type {HTMLElement} */ (document.querySelector('[data-svelterust-root]'));
	target.innerHTML = '';
	root = mount(Root, { target, props: root_props });
	void hydrated;
}
