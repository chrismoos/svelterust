import { base64_to_bytes, bytes_to_base64 } from './polyfills.js';

/** @type {any} */
const host = /** @type {any} */ (globalThis).__svelterust_host;

/**
 * @param {number} request_id
 * @param {URL} base_url
 * @param {any[]} fetched
 */
export function make_fetch(request_id, base_url, fetched) {
	/** @param {any} input @param {any} [init] */
	return async function fetch(input, init) {
		const request = new Request(input instanceof Request ? input : new URL(String(input), base_url).href, init);
		const req_bytes =
			request.method === 'GET' || request.method === 'HEAD' ? null : new Uint8Array(await request.arrayBuffer());
		const response = await host.fetch({
			request_id,
			url: request.url,
			method: request.method,
			headers: [...request.headers.entries()],
			body: req_bytes && req_bytes.length ? bytes_to_base64(req_bytes) : null,
			credentials: request.credentials
		});
		const bytes = base64_to_bytes(response.body);
		const res = new Response(bytes, {
			status: response.status,
			statusText: response.status_text,
			headers: response.headers
		});
		Object.defineProperty(res, 'url', { value: request.url, configurable: true });
		if (response.inline) {
			const text = new TextDecoder().decode(bytes);
			fetched.push({
				url: request.url,
				method: request.method,
				body_hash: req_bytes && req_bytes.length ? hash(req_bytes) : null,
				response: {
					status: response.status,
					statusText: response.status_text,
					headers: response.inline_headers,
					body: text
				}
			});
		}
		return res;
	};
}

/**
 * djb2. Must match `hash` in runtime/client/fetcher.js.
 *
 * @param {Uint8Array} bytes
 */
export function hash(bytes) {
	let h = 5381;
	for (let i = 0; i < bytes.length; i++) h = ((h << 5) + h + bytes[i]) | 0;
	return (h >>> 0).toString(36);
}

