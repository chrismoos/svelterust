// QuickJS does not provide these globals.
import URL from 'core-js-pure/actual/url';
import URLSearchParams from 'core-js-pure/actual/url-search-params';

/** @type {any} */
const g = globalThis;
const host = g.__svelterust_host;

// Svelte needs AsyncLocalStorage for async rendering, except in WebContainers, where it renders
// one page at a time. The engine does the same, so it uses that path.
g.process ??= { env: {} };
try {
	Object.defineProperty(g.process, 'versions', {
		value: { ...(g.process.versions ?? {}), webcontainer: 'svelterust' },
		configurable: true
	});
} catch {
	g.process.versions = { ...(g.process.versions ?? {}), webcontainer: 'svelterust' };
}

// With relative paths, an asset's URL depends on the page that is rendered, so it is computed each
// time it is used.
g.__svelterust_assets_root ??= '';
g.__svelterust_asset_url = (/** @type {string} */ file) => {
	const url = () => `${g.__svelterust_assets_root}/${file}`;
	return { toString: url, valueOf: url, toJSON: url, [Symbol.toPrimitive]: url };
};

if (typeof g.URL === 'undefined') {
	g.URL = URL;
} else {
	// Some engines reject a URL-like base object, such as SvelteKit's tracked `event.url`.
	const NativeURL = g.URL;
	g.URL = class URL extends NativeURL {
		/** @param {any} url @param {any} [base] */
		constructor(url, base) {
			super(
				typeof url === 'object' && url !== null ? String(url) : url,
				base !== undefined && typeof base !== 'string' ? String(base) : base
			);
		}
	};
}
if (typeof g.URLSearchParams === 'undefined') g.URLSearchParams = URLSearchParams;

if (typeof g.queueMicrotask === 'undefined') {
	g.queueMicrotask = (/** @type {() => void} */ fn) => Promise.resolve().then(fn);
}

const format = (/** @type {any[]} */ args) =>
	args
		.map((a) => {
			if (typeof a === 'string') return a;
			if (a instanceof Error) return `${a.name}: ${a.message}\n${a.stack ?? ''}`;
			try {
				return JSON.stringify(a);
			} catch {
				return String(a);
			}
		})
		.join(' ');

g.console = {
	log: (/** @type {any[]} */ ...a) => host.log('info', format(a)),
	info: (/** @type {any[]} */ ...a) => host.log('info', format(a)),
	debug: (/** @type {any[]} */ ...a) => host.log('debug', format(a)),
	warn: (/** @type {any[]} */ ...a) => host.log('warn', format(a)),
	error: (/** @type {any[]} */ ...a) => host.log('error', format(a)),
	trace: (/** @type {any[]} */ ...a) => host.log('trace', format(a))
};

let next_timer = 1;
const cancelled = new Set();
g.setTimeout = (/** @type {Function} */ fn, /** @type {number} */ ms = 0, /** @type {any[]} */ ...args) => {
	const id = next_timer++;
	host.sleep(Math.max(0, ms | 0)).then(() => {
		if (cancelled.delete(id)) return;
		fn(...args);
	});
	return id;
};
g.clearTimeout = (/** @type {number} */ id) => {
	if (id) cancelled.add(id);
};
g.setInterval = () => {
	throw new Error('setInterval is not available during server rendering');
};
g.clearInterval = g.clearTimeout;

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

/** @param {Uint8Array} bytes */
export function bytes_to_base64(bytes) {
	let out = '';
	let i = 0;
	for (; i + 2 < bytes.length; i += 3) {
		const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
		out += B64[n >> 18] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + B64[n & 63];
	}
	if (i < bytes.length) {
		const n = (bytes[i] << 16) | ((bytes[i + 1] ?? 0) << 8);
		out += B64[n >> 18] + B64[(n >> 12) & 63] + (i + 1 < bytes.length ? B64[(n >> 6) & 63] : '=') + '=';
	}
	return out;
}

/** @param {string} str */
export function base64_to_bytes(str) {
	const clean = str.replace(/[^A-Za-z0-9+/]/g, '');
	const out = new Uint8Array(Math.floor((clean.length * 3) / 4));
	let o = 0;
	for (let i = 0; i < clean.length; i += 4) {
		const n =
			(B64.indexOf(clean[i]) << 18) |
			(B64.indexOf(clean[i + 1]) << 12) |
			((B64.indexOf(clean[i + 2]) & 63) << 6) |
			(B64.indexOf(clean[i + 3]) & 63);
		out[o++] = n >> 16;
		if (i + 2 < clean.length) out[o++] = (n >> 8) & 255;
		if (i + 3 < clean.length) out[o++] = n & 255;
	}
	return out.subarray(0, o);
}

if (typeof g.btoa === 'undefined') {
	g.btoa = (/** @type {string} */ s) => bytes_to_base64(Uint8Array.from(s, (c) => c.charCodeAt(0) & 255));
	g.atob = (/** @type {string} */ s) => String.fromCharCode(...base64_to_bytes(s));
}

class TextEncoder {
	get encoding() {
		return 'utf-8';
	}
	/** @param {string} [str] */
	encode(str = '') {
		const out = [];
		for (const ch of str) {
			let c = /** @type {number} */ (ch.codePointAt(0));
			if (c >= 0xd800 && c <= 0xdfff) c = 0xfffd;
			if (c < 0x80) out.push(c);
			else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
			else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
			else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
		}
		return new Uint8Array(out);
	}
}

class TextDecoder {
	get encoding() {
		return 'utf-8';
	}
	/** @param {ArrayBuffer | ArrayBufferView} [input] */
	decode(input) {
		if (!input) return '';
		const bytes =
			input instanceof Uint8Array
				? input
				: ArrayBuffer.isView(input)
					? new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
					: new Uint8Array(input);
		let out = '';
		for (let i = 0; i < bytes.length; ) {
			const b = bytes[i];
			let c = 0xfffd;
			let n = 1;
			if (b < 0x80) c = b;
			else if (b >= 0xc2 && b < 0xe0 && i + 1 < bytes.length) {
				c = ((b & 31) << 6) | (bytes[i + 1] & 63);
				n = 2;
			} else if (b >= 0xe0 && b < 0xf0 && i + 2 < bytes.length) {
				c = ((b & 15) << 12) | ((bytes[i + 1] & 63) << 6) | (bytes[i + 2] & 63);
				n = 3;
			} else if (b >= 0xf0 && b < 0xf5 && i + 3 < bytes.length) {
				c = ((b & 7) << 18) | ((bytes[i + 1] & 63) << 12) | ((bytes[i + 2] & 63) << 6) | (bytes[i + 3] & 63);
				n = 4;
			}
			out += String.fromCodePoint(c);
			i += n;
		}
		return out.charCodeAt(0) === 0xfeff ? out.slice(1) : out;
	}
}

if (typeof g.TextEncoder === 'undefined') g.TextEncoder = TextEncoder;
if (typeof g.TextDecoder === 'undefined') g.TextDecoder = TextDecoder;

class Headers {
	/** @type {Map<string, string>} */
	#map = new Map();
	/** @param {any} [init] */
	constructor(init) {
		if (!init) return;
		if (init instanceof Headers) init.forEach((v, k) => this.append(k, v));
		else if (Array.isArray(init) || typeof init[Symbol.iterator] === 'function') {
			for (const [k, v] of init) this.append(k, v);
		} else for (const k of Object.keys(init)) this.append(k, init[k]);
	}
	/** @param {string} k @param {string} v */
	append(k, v) {
		const key = k.toLowerCase();
		const prev = this.#map.get(key);
		this.#map.set(key, prev === undefined ? String(v) : `${prev}, ${v}`);
	}
	/** @param {string} k @param {string} v */
	set(k, v) {
		this.#map.set(k.toLowerCase(), String(v));
	}
	/** @param {string} k */
	get(k) {
		return this.#map.get(k.toLowerCase()) ?? null;
	}
	/** @param {string} k */
	has(k) {
		return this.#map.has(k.toLowerCase());
	}
	/** @param {string} k */
	delete(k) {
		this.#map.delete(k.toLowerCase());
	}
	/** @param {(v: string, k: string, h: Headers) => void} fn */
	forEach(fn) {
		for (const [k, v] of this.entries()) fn(v, k, this);
	}
	*entries() {
		yield* [...this.#map.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
	}
	*keys() {
		for (const [k] of this.entries()) yield k;
	}
	*values() {
		for (const [, v] of this.entries()) yield v;
	}
	[Symbol.iterator]() {
		return this.entries();
	}
}

/** @param {any} body */
function body_to_bytes(body) {
	if (body == null) return null;
	if (typeof body === 'string') return new TextEncoder().encode(body);
	if (body instanceof Uint8Array) return body;
	if (body instanceof ArrayBuffer) return new Uint8Array(body);
	if (ArrayBuffer.isView(body)) return new Uint8Array(body.buffer, body.byteOffset, body.byteLength);
	if (body instanceof URLSearchParams) return new TextEncoder().encode(body.toString());
	if (body instanceof FormDataPolyfill) return new TextEncoder().encode(body.to_urlencoded());
	throw new Error('Unsupported body type during server rendering');
}

class Body {
	/** @type {Uint8Array | null} */
	_bytes = null;
	bodyUsed = false;
	_take() {
		if (this.bodyUsed) throw new TypeError('Body has already been consumed');
		this.bodyUsed = true;
		return this._bytes ?? new Uint8Array(0);
	}
	async arrayBuffer() {
		const b = this._take();
		return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength);
	}
	async bytes() {
		return this._take().slice();
	}
	async text() {
		return new TextDecoder().decode(this._take());
	}
	async json() {
		return JSON.parse(await this.text());
	}
	async formData() {
		const fd = new FormDataPolyfill();
		for (const [k, v] of new URLSearchParams(await this.text())) fd.append(k, v);
		return fd;
	}
	get body() {
		return this._bytes;
	}
}

class Request extends Body {
	/** @param {any} input @param {any} [init] */
	constructor(input, init = {}) {
		super();
		const from = input instanceof Request ? input : null;
		this.url = from ? from.url : String(input);
		this.method = (init.method ?? from?.method ?? 'GET').toUpperCase();
		this.headers = new Headers(init.headers ?? from?.headers);
		this._bytes = init.body !== undefined ? body_to_bytes(init.body) : (from?._bytes ?? null);
		this.credentials = init.credentials ?? from?.credentials ?? 'same-origin';
		this.signal = init.signal ?? null;
		if (init.body instanceof URLSearchParams && !this.headers.has('content-type')) {
			this.headers.set('content-type', 'application/x-www-form-urlencoded;charset=UTF-8');
		}
		if (init.body instanceof FormDataPolyfill && !this.headers.has('content-type')) {
			this.headers.set('content-type', 'application/x-www-form-urlencoded;charset=UTF-8');
		}
	}
	clone() {
		return new Request(this);
	}
}

class Response extends Body {
	/** @param {any} [body] @param {any} [init] */
	constructor(body, init = {}) {
		super();
		this._bytes = body_to_bytes(body);
		this.status = init.status ?? 200;
		this.statusText = init.statusText ?? '';
		this.headers = new Headers(init.headers);
		this.url = init.url ?? '';
		this.redirected = false;
		this.type = 'basic';
		if (typeof body === 'string' && !this.headers.has('content-type')) {
			this.headers.set('content-type', 'text/plain;charset=UTF-8');
		}
	}
	get ok() {
		return this.status >= 200 && this.status < 300;
	}
	clone() {
		const r = new Response(this._bytes, { status: this.status, statusText: this.statusText, headers: this.headers });
		r.url = this.url;
		return r;
	}
	/** @param {any} data @param {any} [init] */
	static json(data, init = {}) {
		const headers = new Headers(init.headers);
		if (!headers.has('content-type')) headers.set('content-type', 'application/json');
		return new Response(JSON.stringify(data), { ...init, headers });
	}
	/** @param {string} url @param {number} [status] */
	static redirect(url, status = 302) {
		return new Response(null, { status, headers: { location: url } });
	}
	static error() {
		return new Response(null, { status: 0 });
	}
}

class FormDataPolyfill {
	/** @type {[string, string][]} */
	#entries = [];
	/** @param {string} k @param {any} v */
	append(k, v) {
		this.#entries.push([k, String(v)]);
	}
	/** @param {string} k @param {any} v */
	set(k, v) {
		this.delete(k);
		this.append(k, v);
	}
	/** @param {string} k */
	get(k) {
		return this.#entries.find(([n]) => n === k)?.[1] ?? null;
	}
	/** @param {string} k */
	getAll(k) {
		return this.#entries.filter(([n]) => n === k).map(([, v]) => v);
	}
	/** @param {string} k */
	has(k) {
		return this.#entries.some(([n]) => n === k);
	}
	/** @param {string} k */
	delete(k) {
		this.#entries = this.#entries.filter(([n]) => n !== k);
	}
	*entries() {
		yield* this.#entries;
	}
	[Symbol.iterator]() {
		return this.entries();
	}
	to_urlencoded() {
		return new URLSearchParams(this.#entries).toString();
	}
}

if (typeof g.Headers === 'undefined') g.Headers = Headers;
if (typeof g.Request === 'undefined') g.Request = Request;
if (typeof g.Response === 'undefined') g.Response = Response;
if (typeof g.FormData === 'undefined') g.FormData = FormDataPolyfill;

if (typeof g.structuredClone === 'undefined') {
	g.structuredClone = (/** @type {any} */ v) => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)));
}

if (typeof g.crypto === 'undefined') {
	g.crypto = {
		/** @param {Uint8Array} arr */
		getRandomValues(arr) {
			const bytes = base64_to_bytes(host.random_bytes(arr.byteLength));
			new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength).set(bytes);
			return arr;
		},
		randomUUID() {
			const b = this.getRandomValues(new Uint8Array(16));
			b[6] = (b[6] & 0x0f) | 0x40;
			b[8] = (b[8] & 0x3f) | 0x80;
			const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
			return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
		}
	};
}
