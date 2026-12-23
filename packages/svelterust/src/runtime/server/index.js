import './polyfills.js';
import { render as svelte_render } from 'svelte/server';
import Root from '../components/root.svelte';
import { HttpError, Redirect } from '../kit.js';
import { empty_uses, exec, revive_streams, run_universal_load } from '../shared.js';
import { render_fetch, set_server_context } from './context.js';
import { set_matcher, set_paths } from '../app/paths.js';
import { decode, set_transport } from '../transport.js';
import { register, remote_fetch } from '../app/server.js';
export { call_remote } from '../app/server.js';

const configured_paths = { base: __SVELTERUST_BASE__, assets: __SVELTERUST_ASSETS__ || __SVELTERUST_BASE__ };
/** @param {string} assets */
const set_asset_root = (assets) => (/** @type {any} */ (globalThis).__svelterust_assets_root = assets);
set_asset_root(configured_paths.assets);
import { make_fetch } from './fetch.js';


/**
 * @typedef {{ component: any, universal: Record<string, any> | null }} ServerNode
 * @typedef {{
 *   nodes: ServerNode[],
 *   routes?: { id: string, pattern: string, params: any[] }[],
 *   matchers: Record<string, { match: (param: string) => boolean }>,
 *   hooks: Record<string, any>,
 *   schemas?: Record<string, Record<string, any>>,
 *   remotes?: { prefix: string, module: Record<string, any>, kinds: Record<string, any> }[],
 * }} ServerManifest
 */

/** @type {ServerManifest} */
let manifest;

/** @param {ServerManifest} m */
export function init(m) {
	manifest = m;
	set_transport(m.hooks.transport);
	for (const r of m.remotes ?? []) register(r.prefix, r.module, r.kinds);
	const compiled = (m.routes ?? []).map((r) => ({ id: r.id, pattern: new RegExp(r.pattern), params: r.params }));
	/** @type {Record<string, (param: string) => boolean>} */
	const matcher_fns = {};
	for (const [name, mod] of Object.entries(m.matchers ?? {})) matcher_fns[name] = mod.match;
	set_matcher(async (pathname) => {
		let target = pathname;
		if (typeof m.hooks.reroute === 'function') {
			const rerouted = await m.hooks.reroute({ url: new URL(pathname, 'http://svelterust.local') });
			if (typeof rerouted === 'string') target = rerouted;
		}
		for (const route of compiled) {
			const m = route.pattern.exec(target);
			if (!m) continue;
			const params = exec(m, route.params, matcher_fns);
			if (params) return { id: route.id, params };
		}
		return null;
	});
}

const OPTION_KEYS = ['ssr', 'csr', 'prerender', 'trailingSlash'];

export function node_options() {
	return manifest.nodes.map((node) => {
		/** @type {Record<string, any>} */
		const out = {};
		if (!node.universal) return out;
		for (const key of OPTION_KEYS) {
			if (key in node.universal) out[key] = node.universal[key];
		}
		if (typeof node.universal.load === 'function') out.load = true;
		if ('entries' in node.universal) out.entries = true;
		return out;
	});
}

/** @param {[string, string]} args matcher name and parameter value */
export function match_param([name, value]) {
	const matcher = manifest.matchers[name];
	if (!matcher) throw new Error(`Missing parameter matcher "${name}"`);
	return !!matcher.match(value);
}

/** @param {string} href */
export async function reroute(href) {
	const fn = manifest.hooks.reroute;
	if (!fn) return null;
	const result = await fn({ url: new URL(href), fetch: globalThis.fetch });
	return typeof result === 'string' ? result : null;
}

/** @param {{ id: string, value: any }} input */
export async function validate_remote({ id, value }) {
	const slash = id.lastIndexOf('/');
	const schema = manifest.schemas?.[id.slice(0, slash)]?.[id.slice(slash + 1)];
	if (!schema) return { value };
	const result = await schema['~standard'].validate(value);
	if (result.issues) {
		return {
			issues: result.issues.map((/** @type {any} */ i) => ({
				message: i.message,
				path: (i.path ?? []).map((/** @type {any} */ p) => String(typeof p === 'object' ? p.key : p))
			}))
		};
	}
	return { value: result.value };
}

/** @param {number} index */
export async function entries(index) {
	const fn = manifest.nodes[index]?.universal?.entries;
	return fn ? await fn() : [];
}

/**
 * @typedef {{
 *   request_id: number,
 *   url: string,
 *   route: { id: string | null },
 *   params: Record<string, string>,
 *   nodes: { index: number, server: { data: any } | null }[],
 *   status: number,
 *   error: App.Error | null,
 *   form: any,
 *   remote_form: { id: string, result: any } | null,
 *   env: Record<string, string>,
 *   paths?: { base: string, assets: string },
 * }} RenderInput
 */

/** @param {RenderInput} input */
export async function render(input) {
	const url = new URL(input.url);
	/** @type {any[]} */
	const fetched = [];
	/** @type {Record<string, string>} */
	const headers = {};
	const fetch = make_fetch(input.request_id, url, fetched);
	/** @type {Promise<Record<string, any> | null>[]} */
	const results = [];

	const set_headers = (/** @type {Record<string, string>} */ h) => {
		for (const key of Object.keys(h)) {
			const lower = key.toLowerCase();
			if (lower === 'set-cookie') throw new Error('Use cookies.set() in a Rust load to set cookies');
			if (lower in headers) throw new Error(`"${key}" header is already set`);
			headers[lower] = h[key];
		}
	};

	for (let i = 0; i < input.nodes.length; i++) {
		const entry = input.nodes[i];
		const node = manifest.nodes[entry.index];
		// Streamed values render in their pending state on the server.
		const server_data = decode(revive_streams(entry.server?.data ?? null, () => new Promise(() => {})));
		const load = node.universal?.load;
		if (!load) {
			results.push(Promise.resolve(server_data));
			continue;
		}
		const parent = async () => {
			/** @type {Record<string, any>} */
			const merged = {};
			for (let j = 0; j < i; j++) Object.assign(merged, await results[j]);
			return merged;
		};
		results.push(
			run_universal_load({
				load,
				url,
				params: input.params,
				route: input.route,
				data: server_data,
				parent,
				fetch,
				set_headers,
				uses: empty_uses()
			})
		);
	}

	/** @type {Record<string, any>[]} */
	const data = [];
	let merged = {};
	for (let i = 0; i < results.length; i++) {
		try {
			merged = { ...merged, ...((await results[i]) ?? {}) };
		} catch (e) {
			for (const p of results.slice(i + 1)) p.catch(() => {});
			return load_failure(e, i);
		}
		data.push(merged);
	}

	const components = input.nodes.map((n) => manifest.nodes[n.index].component);
	const form = decode(input.form);
	const render_phase = async () => {
		/** @type {Record<string, any>} */
		const remote = {};
		const paths = input.paths ?? configured_paths;
		set_paths(paths);
		set_asset_root(paths.assets);
		set_server_context({
			fetch,
			remote,
			remote_form: input.remote_form ?? null,
			page: {
				url,
				params: input.params,
				route: input.route,
				status: input.status,
				error: input.error,
				data: data[data.length - 1] ?? {},
				form
			},
			env: input.env
		});
		try {
			const rendered = await svelte_render(Root, {
				props: { components, data, form, params: input.params }
			});
			return { type: 'page', head: rendered.head, body: rendered.body, headers, fetched, remote };
		} catch (e) {
			return load_failure(e, input.nodes.length - 1, true);
		} finally {
			set_server_context(null);
			set_paths(configured_paths);
			set_asset_root(configured_paths.assets);
		}
	};
	// Page state and `fetch` are global, so one render runs at a time per engine.
	const result = render_queue.then(render_phase);
	render_queue = result.then(
		() => {},
		() => {}
	);
	return result;
}

/** @type {Promise<void>} */
let render_queue = Promise.resolve();

/** Returns the `fetch` of the render or remote call in progress. */
/** @type {any} */ (globalThis).fetch = (/** @type {any} */ input, /** @type {any} */ init) =>
	(remote_fetch() ?? render_fetch())(input, init);

/** @param {any} e @param {number} position @param {boolean} [rendering] */
function load_failure(e, position, rendering = false) {
	if (e instanceof Redirect) {
		return { type: 'redirect', status: e.status, location: e.location };
	}
	if (e instanceof HttpError) {
		return { type: 'error', status: e.status, error: e.body, position, unexpected: false, rendering };
	}
	return {
		type: 'error',
		status: 500,
		error: null,
		position,
		unexpected: true,
		rendering,
		message: e instanceof Error ? e.message : String(e),
		stack: e instanceof Error ? (e.stack ?? '') : ''
	};
}
