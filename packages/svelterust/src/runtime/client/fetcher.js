export const native_fetch = globalThis.fetch.bind(globalThis);

/** @type {Map<string, { status: number, statusText: string, headers: Record<string, string>, body: string }>} */
const cache = new Map();

/** @param {string} method @param {string} url @param {string | null} body_hash */
function key(method, url, body_hash) {
	return `${method} ${url} ${body_hash ?? ''}`;
}

/**
 * djb2. Must match `hash` in runtime/server/fetch.js.
 *
 * @param {Uint8Array} bytes
 */
function hash(bytes) {
	let h = 5381;
	for (let i = 0; i < bytes.length; i++) h = ((h << 5) + h + bytes[i]) | 0;
	return (h >>> 0).toString(36);
}

/**
 * @param {{ url: string, method: string, body_hash: string | null, response: any }[]} entries
 */
export function init_fetch_cache(entries) {
	for (const e of entries ?? []) cache.set(key(e.method, e.url, e.body_hash), e.response);
}

/** @param {Request} request */
export async function cached_fetch(request) {
	if (cache.size > 0) {
		const body = request.method === 'GET' || request.method === 'HEAD' ? null : new Uint8Array(await request.clone().arrayBuffer());
		const k = key(request.method, request.url, body && body.length ? hash(body) : null);
		const hit = cache.get(k);
		if (hit) {
			cache.delete(k);
			return new Response(hit.body, { status: hit.status, statusText: hit.statusText, headers: hit.headers });
		}
	}
	return native_fetch(request);
}
