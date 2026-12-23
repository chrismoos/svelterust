// With relative paths, the server sets these for each render and the browser sets them at startup.
export let base = __SVELTERUST_BASE__;
export let assets = __SVELTERUST_ASSETS__ || __SVELTERUST_BASE__;

/** @type {((pathname: string) => Promise<{ id: string, params: Record<string, string> } | null>) | null} */
let route_matcher = null;

/** @param {{ base: string, assets: string }} paths */
export function set_paths(paths) {
	base = paths.base;
	assets = paths.assets;
}

/** @param {(pathname: string) => Promise<{ id: string, params: Record<string, string> } | null>} fn */
export function set_matcher(fn) {
	route_matcher = fn;
}

/**
 * @param {string} id
 * @param {Record<string, string | undefined>} [params]
 */
export function resolve(id, params = {}) {
	const segments = id.split('/').filter((s) => s && !/^\(.+\)$/.test(s));
	const out = [];
	for (const segment of segments) {
		const rest = /^\[\.\.\.(\w+)(?:=\w+)?\]$/.exec(segment);
		const optional = /^\[\[(\w+)(?:=\w+)?\]\]$/.exec(segment);
		if (rest || optional) {
			const value = params[/** @type {RegExpExecArray} */ (rest ?? optional)[1]];
			if (value) out.push(rest ? value.split('/').map(encodeURIComponent).join('/') : encodeURIComponent(value));
			continue;
		}
		out.push(
			segment.replace(/\[(\w+)(?:=\w+)?\]/g, (_, name) => {
				const value = params[name];
				if (value === undefined) throw new Error(`Missing parameter "${name}" for ${id}`);
				return encodeURIComponent(value);
			})
		);
	}
	return base + '/' + out.join('/');
}

/** @param {string} file */
export function asset(file) {
	return assets + (file.startsWith('/') ? file : '/' + file);
}

/**
 * @param {URL | string} url
 * @returns {Promise<{ id: string, params: Record<string, string> } | null>}
 */
export async function match(url) {
	if (!route_matcher) return null;
	const parsed = url instanceof URL ? url : new URL(url, 'http://svelterust.local');
	let pathname = parsed.pathname;
	const prefix = __SVELTERUST_BASE__;
	if (prefix) {
		if (pathname === prefix) pathname = '/';
		else if (pathname.startsWith(prefix + '/')) pathname = pathname.slice(prefix.length);
		else return null;
	}
	return route_matcher(pathname);
}
