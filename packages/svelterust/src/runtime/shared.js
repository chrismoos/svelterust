import { HttpError, Redirect } from './kit.js';

export const DATA_SUFFIX = '/__data.json';
export const TRAILING_SLASH_PARAM = 'x-sveltekit-trailing-slash';
export const INVALIDATED_PARAM = 'x-sveltekit-invalidated';

/**
 * @typedef {{ name: string, matcher: string | null, optional: boolean, rest: boolean, chained: boolean }} RouteParam
 * @typedef {{
 *   dependencies: Set<string>,
 *   params: Set<string>,
 *   parent: boolean,
 *   route: boolean,
 *   url: boolean,
 *   search_params: Set<string>,
 * }} Uses
 */

/**
 * Returns `undefined` when a matcher rejects a value.
 *
 * @param {RegExpMatchArray} match
 * @param {RouteParam[]} params
 * @param {Record<string, (param: string) => boolean>} matchers
 */
export function exec(match, params, matchers) {
	/** @type {Record<string, string>} */
	const result = {};
	for (let i = 0; i < params.length; i++) {
		const param = params[i];
		const raw = match[i + 1];
		if (raw === undefined) {
			if (param.rest) result[param.name] = '';
			continue;
		}
		let value;
		try {
			value = decodeURIComponent(raw);
		} catch {
			return undefined;
		}
		if (param.matcher) {
			const matcher = matchers[param.matcher];
			if (!matcher) throw new Error(`Missing parameter matcher "${param.matcher}"`);
			if (!matcher(value)) return undefined;
		}
		result[param.name] = value;
	}
	return result;
}

/** @returns {Uses} */
export function empty_uses() {
	return {
		dependencies: new Set(),
		params: new Set(),
		parent: false,
		route: false,
		url: false,
		search_params: new Set()
	};
}

/**
 * @param {URL} url
 * @param {() => void} on_url
 * @param {(name: string) => void} on_search_param
 */
export function make_trackable(url, on_url, on_search_param) {
	const tracked = new URL(url);
	const search = tracked.searchParams;
	const tracked_search = new Proxy(search, {
		get(target, key) {
			const value = /** @type {any} */ (target)[key];
			if (typeof value !== 'function') {
				on_url();
				return value;
			}
			if (key === 'get' || key === 'getAll' || key === 'has') {
				return (/** @type {string} */ name, /** @type {any[]} */ ...rest) => {
					on_search_param(name);
					return value.call(target, name, ...rest);
				};
			}
			return (/** @type {any[]} */ ...args) => {
				on_url();
				return value.apply(target, args);
			};
		}
	});
	return new Proxy(tracked, {
		get(target, key) {
			if (key === 'searchParams') return tracked_search;
			if (key === 'hash') throw new Error('url.hash is not available inside load, it is never sent to the server');
			on_url();
			const value = /** @type {any} */ (target)[key];
			return typeof value === 'function' ? value.bind(target) : value;
		}
	});
}

/**
 * @param {{
 *   load: Function,
 *   url: URL,
 *   params: Record<string, string>,
 *   route: { id: string | null },
 *   data: any,
 *   parent: () => Promise<Record<string, any>>,
 *   fetch: typeof fetch,
 *   set_headers: (headers: Record<string, string>) => void,
 *   uses: Uses,
 * }} options
 */
export async function run_universal_load({ load, url, params, route, data, parent, fetch, set_headers, uses }) {
	let tracking = true;
	const track = (/** @type {() => void} */ fn) => {
		if (tracking) fn();
	};
	const event = {
		url: make_trackable(
			url,
			() => track(() => (uses.url = true)),
			(name) => track(() => uses.search_params.add(name))
		),
		params: new Proxy(params, {
			get(target, key) {
				if (typeof key === 'string') track(() => uses.params.add(key));
				return target[/** @type {string} */ (key)];
			}
		}),
		route: {
			get id() {
				track(() => (uses.route = true));
				return route.id;
			}
		},
		data,
		fetch,
		setHeaders: set_headers,
		/** @param {...string} deps */
		depends(...deps) {
			for (const dep of deps) {
				const href = new URL(dep, url).href;
				uses.dependencies.add(href);
			}
		},
		parent() {
			track(() => (uses.parent = true));
			return parent();
		},
		/** @template T @param {() => T} fn */
		untrack(fn) {
			tracking = false;
			try {
				return fn();
			} finally {
				tracking = true;
			}
		}
	};
	const result = await load.call(null, event);
	if (result != null && (typeof result !== 'object' || Array.isArray(result))) {
		throw new Error(`a load function must return an object or nothing, got ${Array.isArray(result) ? 'an array' : typeof result}`);
	}
	return result ?? null;
}

/** @param {any} e @returns {{ status: number, body: App.Error } | null} */
export function http_error_of(e) {
	if (e instanceof HttpError) return { status: e.status, body: e.body };
	return null;
}

/** @param {any} e */
export function is_redirect(e) {
	return e instanceof Redirect;
}

/**
 * @param {URL} url
 * @param {string | null} invalidated
 */
export function data_url(url, invalidated) {
	const data = new URL(url);
	let path = data.pathname;
	if (path.length > 1 && path.endsWith('/')) {
		path = path.slice(0, -1);
		data.searchParams.set(TRAILING_SLASH_PARAM, '1');
	}
	data.pathname = (path === '/' ? '' : path) + DATA_SUFFIX;
	if (invalidated !== null) data.searchParams.set(INVALIDATED_PARAM, invalidated);
	data.hash = '';
	return data;
}

/** @param {unknown} value */
export function is_plain_object(value) {
	if (value === null || typeof value !== 'object') return false;
	const proto = Object.getPrototypeOf(value);
	return proto === Object.prototype || proto === null;
}

export const STREAM_KEY = '__svelterust_stream';

/**
 * @param {any} value
 * @param {(id: number) => Promise<any>} promise_for
 * @returns {any}
 */
export function revive_streams(value, promise_for) {
	if (Array.isArray(value)) return value.map((v) => revive_streams(v, promise_for));
	if (value && typeof value === 'object') {
		const keys = Object.keys(value);
		if (keys.length === 1 && keys[0] === STREAM_KEY && typeof value[STREAM_KEY] === 'number') {
			return promise_for(value[STREAM_KEY]);
		}
		/** @type {Record<string, any>} */
		const out = {};
		for (const k of keys) out[k] = revive_streams(value[k], promise_for);
		return out;
	}
	return value;
}

/**
 * The argument is in the path, because a static host ignores query strings.
 *
 * @param {string} base
 * @param {string} id
 * @param {any} arg
 */
export function prerender_url(base, id, arg) {
	if (arg === undefined) return `${base}/_app/remote/${id}/~-`;
	const bytes = new TextEncoder().encode(JSON.stringify(arg));
	let binary = '';
	for (const b of bytes) binary += String.fromCharCode(b);
	const encoded = btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
	return `${base}/_app/remote/${id}/~${encoded}`;
}
