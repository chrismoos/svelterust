// The Rust binary calls `init` once per engine and `respond` once per request.
import './shims.js';
import { AsyncLocalStorage } from 'node:async_hooks';
import 'svelterust:instrumentation';
import { server } from 'svelterust:kit-instance';
import { NULL_BODY_STATUSES } from './web.js';

/** @type {any} */
const host = /** @type {any} */ (globalThis).__svelterust_host;

/** @type {string | null} */
let configured_origin = null;

/**
 * Scoped to the request, so that an untrusted `Host` header does not affect other requests.
 *
 * @type {AsyncLocalStorage<string>}
 */
const request_origin = new AsyncLocalStorage();

/** @param {string} origin */
function is_self_origin(origin) {
	return (configured_origin !== null && origin === configured_origin) || origin === request_origin.getStore();
}

const network_fetch = /** @type {any} */ (globalThis).fetch;

/** @type {any} */ (globalThis).fetch = async function fetch(/** @type {any} */ input, /** @type {any} */ init) {
	const request = new Request(input, init);
	if (!is_self_origin(new URL(request.url).origin)) return network_fetch(request);
	if (request.signal.aborted) throw request.signal.reason;
	const body = request.body ? new Uint8Array(await request.arrayBuffer()) : null;
	// A network fetch adds these headers, so loopback requests get them too.
	const defaults = {
		accept: '*/*',
		'accept-language': '*',
		'sec-fetch-mode': request.mode,
		'user-agent': 'svelterust'
	};
	for (const [k, v] of Object.entries(defaults)) {
		if (!request.headers.has(k)) request.headers.set(k, v);
	}
	/** @type {[string, string][]} */
	const headers = [];
	request.headers.forEach((v, k) => headers.push([k, v]));
	const reply = await host.loopback(
		JSON.stringify({ url: request.url, method: request.method, headers }),
		body && body.length ? body : undefined
	);
	const out = JSON.parse(reply.meta);
	if (out.error) throw new TypeError(`fetch failed: ${out.error}`);
	const null_body = NULL_BODY_STATUSES.includes(out.status) || request.method === 'HEAD';
	return new Response(null_body ? null : reply.body, {
		status: out.status,
		headers: out.headers
	});
};

/** @param {Record<string, string>} env */
export async function init(env) {
	configured_origin = env.ORIGIN ? new URL(env.ORIGIN).origin : null;
	await server.init({
		env,
		read: (/** @type {string} */ file) => {
			const data = host.read_asset(file);
			if (data == null) throw new Error(`${file} is not part of the build`);
			return new Response(data).body;
		}
	});
	return null;
}

/**
 * @param {{
 *   request_id: number,
 *   url: string,
 *   method: string,
 *   headers: [string, string][],
 *   has_body: boolean,
 *   client_address: string | null,
 * }} req
 */
export async function respond(req) {
	const origin = new URL(req.url).origin;
	return request_origin.run(origin, async () => {
		const headers = new Headers();
		for (const [k, v] of req.headers) headers.append(k, v);
		const body = req.has_body && req.method !== 'GET' && req.method !== 'HEAD' ? host.take_request_body(req.request_id) : null;
		const request = new Request(req.url, {
			method: req.method,
			headers,
			body: body ?? undefined,
			// @ts-expect-error not in every Request type
			duplex: body ? 'half' : undefined
		});
		const response = await server.respond(request, {
			getClientAddress: () => {
				if (!req.client_address) throw new Error('The client address is not available');
				return req.client_address;
			},
			platform: { rust: rust_bridge(req.request_id) }
		});

		/** @type {[string, string][]} */
		const out_headers = [];
		response.headers.forEach((value, key) => {
			if (key !== 'set-cookie') out_headers.push([key, value]);
		});
		for (const cookie of response.headers.getSetCookie?.() ?? []) out_headers.push(['set-cookie', cookie]);

		if (!response.body) return { status: response.status, headers: out_headers, stream: false };
		pump(response.body, req.request_id);
		return { status: response.status, headers: out_headers, stream: true };
	});
}

/** @param {ReadableStream<Uint8Array>} body @param {number} id */
async function pump(body, id) {
	const reader = body.getReader();
	try {
		for (;;) {
			const { done, value } = await reader.read();
			if (done) break;
			if (value?.length) host.body_chunk(id, value);
		}
		host.body_end(id, null);
	} catch (e) {
		host.body_end(id, String(e));
	}
}

/** @param {number} request_id */
function rust_bridge(request_id) {
	return {
		/** @param {string} name @param {any} [args] */
		async call(name, args) {
			const out = await host.rust_call(request_id, name, JSON.stringify(args ?? null));
			const result = JSON.parse(out);
			if (result.error) throw new Error(result.error);
			return result.value;
		}
	};
}
