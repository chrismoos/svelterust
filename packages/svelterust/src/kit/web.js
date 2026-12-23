// LLRT's versions drop stream bodies, url-encoded and multipart form data, and `TransformStream`.
import {
	ReadableStream,
	WritableStream,
	TransformStream,
	ByteLengthQueuingStrategy,
	CountQueuingStrategy
} from 'web-streams-polyfill';

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** @param {Uint8Array[]} chunks */
function concat(chunks) {
	let length = 0;
	for (const c of chunks) length += c.length;
	const out = new Uint8Array(length);
	let offset = 0;
	for (const c of chunks) {
		out.set(c, offset);
		offset += c.length;
	}
	return out;
}

/** @param {any} value */
function to_bytes(value) {
	if (value instanceof Uint8Array) return value;
	if (value instanceof ArrayBuffer) return new Uint8Array(value);
	if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
	return encoder.encode(String(value));
}

/** @param {ReadableStream<Uint8Array>} stream */
async function read_all(stream) {
	const reader = stream.getReader();
	/** @type {Uint8Array[]} */
	const chunks = [];
	for (;;) {
		const { done, value } = await reader.read();
		if (done) break;
		chunks.push(to_bytes(value));
	}
	return concat(chunks);
}

/** @param {Uint8Array} bytes */
function stream_of(bytes) {
	return new ReadableStream({
		type: 'bytes',
		start(controller) {
			if (bytes.length) controller.enqueue(bytes.slice());
			controller.close();
		}
	});
}

export class Blob {
	#bytes;
	#type;

	/** @param {any[]} [parts] @param {{ type?: string }} [options] */
	constructor(parts = [], options = {}) {
		this.#bytes = concat(parts.map((p) => (p instanceof Blob ? p.#bytes : to_bytes(p))));
		this.#type = options.type ? String(options.type).toLowerCase() : '';
	}

	get size() {
		return this.#bytes.length;
	}

	get type() {
		return this.#type;
	}

	/** @param {number} [start] @param {number} [end] @param {string} [type] */
	slice(start, end, type) {
		return new Blob([this.#bytes.slice(start, end)], { type });
	}

	async arrayBuffer() {
		return this.#bytes.slice().buffer;
	}

	async bytes() {
		return this.#bytes.slice();
	}

	async text() {
		return decoder.decode(this.#bytes);
	}

	stream() {
		return stream_of(this.#bytes);
	}

	get [Symbol.toStringTag]() {
		return 'Blob';
	}
}

export class File extends Blob {
	#name;
	#last_modified;

	/** @param {any[]} parts @param {string} name @param {{ type?: string, lastModified?: number }} [options] */
	constructor(parts, name, options = {}) {
		super(parts, options);
		this.#name = String(name);
		this.#last_modified = options.lastModified ?? Date.now();
	}

	get name() {
		return this.#name;
	}

	get lastModified() {
		return this.#last_modified;
	}

	get [Symbol.toStringTag]() {
		return 'File';
	}
}

export class FormData {
	/** @type {[string, string | File][]} */
	#entries = [];

	/** @param {string} name @param {any} value @param {string} [filename] */
	static #entry(name, value, filename) {
		if (value instanceof Blob) {
			const file =
				value instanceof File && filename === undefined
					? value
					: new File([value], filename ?? (value instanceof File ? value.name : 'blob'), {
							type: value.type
						});
			return /** @type {[string, File]} */ ([String(name), file]);
		}
		return /** @type {[string, string]} */ ([String(name), String(value)]);
	}

	/** @param {string} name @param {any} value @param {string} [filename] */
	append(name, value, filename) {
		this.#entries.push(FormData.#entry(name, value, filename));
	}

	/** @param {string} name @param {any} value @param {string} [filename] */
	set(name, value, filename) {
		const entry = FormData.#entry(name, value, filename);
		const index = this.#entries.findIndex(([n]) => n === entry[0]);
		if (index === -1) {
			this.#entries.push(entry);
		} else {
			this.#entries[index] = entry;
			this.#entries = this.#entries.filter(([n], i) => i <= index || n !== entry[0]);
		}
	}

	/** @param {string} name */
	get(name) {
		return this.#entries.find(([n]) => n === String(name))?.[1] ?? null;
	}

	/** @param {string} name */
	getAll(name) {
		return this.#entries.filter(([n]) => n === String(name)).map(([, v]) => v);
	}

	/** @param {string} name */
	has(name) {
		return this.#entries.some(([n]) => n === String(name));
	}

	/** @param {string} name */
	delete(name) {
		this.#entries = this.#entries.filter(([n]) => n !== String(name));
	}

	/** @param {(value: string | File, key: string, parent: FormData) => void} fn @param {any} [this_arg] */
	forEach(fn, this_arg) {
		for (const [k, v] of this.#entries) fn.call(this_arg, v, k, this);
	}

	*entries() {
		yield* this.#entries.map(([k, v]) => /** @type {[string, string | File]} */ ([k, v]));
	}

	*keys() {
		for (const [k] of this.#entries) yield k;
	}

	*values() {
		for (const [, v] of this.#entries) yield v;
	}

	[Symbol.iterator]() {
		return this.entries();
	}

	get [Symbol.toStringTag]() {
		return 'FormData';
	}
}

/** @param {string} name */
function header_name(name) {
	const lower = String(name).toLowerCase();
	if (!/^[!#$%&'*+\-.^_`|~0-9a-z]+$/.test(lower)) throw new TypeError(`Invalid header name: ${name}`);
	return lower;
}

/** @param {string} value */
function header_value(value) {
	const trimmed = String(value).replace(/^[\t\n\r ]+|[\t\n\r ]+$/g, '');
	if (/[\0\r\n]/.test(trimmed)) throw new TypeError(`Invalid header value: ${value}`);
	return trimmed;
}

export class Headers {
	/** @type {Map<string, string[]>} */
	#map = new Map();

	/** @param {any} [init] */
	constructor(init) {
		if (init == null) return;
		if (init instanceof Headers || (typeof init.forEach === 'function' && typeof init.entries === 'function' && !Array.isArray(init))) {
			const cookies = typeof init.getSetCookie === 'function' ? init.getSetCookie() : null;
			for (const [k, v] of init.entries()) {
				if (cookies && k.toLowerCase() === 'set-cookie') continue;
				this.append(k, v);
			}
			if (cookies) for (const c of cookies) this.append('set-cookie', c);
		} else if (Array.isArray(init) || typeof init[Symbol.iterator] === 'function') {
			for (const pair of init) {
				const [k, v] = [...pair];
				this.append(k, v);
			}
		} else {
			for (const k of Object.keys(init)) this.append(k, init[k]);
		}
	}

	/** @param {string} name @param {string} value */
	append(name, value) {
		const key = header_name(name);
		const list = this.#map.get(key);
		if (list) list.push(header_value(value));
		else this.#map.set(key, [header_value(value)]);
	}

	/** @param {string} name @param {string} value */
	set(name, value) {
		this.#map.set(header_name(name), [header_value(value)]);
	}

	/** @param {string} name */
	get(name) {
		const list = this.#map.get(header_name(name));
		return list ? list.join(', ') : null;
	}

	getSetCookie() {
		return [...(this.#map.get('set-cookie') ?? [])];
	}

	/** @param {string} name */
	has(name) {
		return this.#map.has(header_name(name));
	}

	/** @param {string} name */
	delete(name) {
		this.#map.delete(header_name(name));
	}

	/** @param {(value: string, key: string, parent: Headers) => void} fn @param {any} [this_arg] */
	forEach(fn, this_arg) {
		for (const [k, v] of this.entries()) fn.call(this_arg, v, k, this);
	}

	*entries() {
		for (const key of [...this.#map.keys()].sort()) {
			const list = /** @type {string[]} */ (this.#map.get(key));
			if (key === 'set-cookie') {
				for (const v of list) yield /** @type {[string, string]} */ ([key, v]);
			} else {
				yield /** @type {[string, string]} */ ([key, list.join(', ')]);
			}
		}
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

	get [Symbol.toStringTag]() {
		return 'Headers';
	}
}

/** @param {FormData} form */
function encode_multipart(form) {
	const boundary = `----svelterust${Math.random().toString(36).slice(2)}${Date.now().toString(36)}`;
	/** @type {Uint8Array[]} */
	const parts = [];
	/** @param {string} s */
	const escape = (s) => s.replace(/\n/g, '%0A').replace(/\r/g, '%0D').replace(/"/g, '%22');
	/** @type {Promise<void>[]} */
	const pending = [];
	for (const [name, value] of form) {
		if (typeof value === 'string') {
			parts.push(
				encoder.encode(
					`--${boundary}\r\nContent-Disposition: form-data; name="${escape(name)}"\r\n\r\n${value.replace(/\r?\n|\r/g, '\r\n')}\r\n`
				)
			);
		} else {
			const head = encoder.encode(
				`--${boundary}\r\nContent-Disposition: form-data; name="${escape(name)}"; filename="${escape(value.name)}"\r\nContent-Type: ${value.type || 'application/octet-stream'}\r\n\r\n`
			);
			const index = parts.length;
			parts.push(head, new Uint8Array(), encoder.encode('\r\n'));
			pending.push(value.bytes().then((b) => void (parts[index + 1] = b)));
		}
	}
	return {
		boundary,
		body: Promise.all(pending).then(() => concat([...parts, encoder.encode(`--${boundary}--\r\n`)]))
	};
}

/** @param {string} header @param {string} param */
function header_param(header, param) {
	const match = new RegExp(`(?:^|;)\\s*${param}\\*?=\\s*(?:"((?:[^"\\\\]|\\\\.)*)"|([^;]*))`, 'i').exec(header);
	if (!match) return null;
	return match[1] !== undefined ? match[1].replace(/\\(.)/g, '$1') : match[2].trim();
}

/** @param {Uint8Array} haystack @param {Uint8Array} needle @param {number} from */
function index_of(haystack, needle, from) {
	outer: for (let i = from; i <= haystack.length - needle.length; i++) {
		for (let j = 0; j < needle.length; j++) if (haystack[i + j] !== needle[j]) continue outer;
		return i;
	}
	return -1;
}

/** @param {Uint8Array} bytes @param {string} boundary */
function decode_multipart(bytes, boundary) {
	const form = new FormData();
	const delimiter = encoder.encode(`--${boundary}`);
	const header_end = encoder.encode('\r\n\r\n');
	let pos = index_of(bytes, delimiter, 0);
	if (pos === -1) throw new TypeError('Invalid multipart body');
	for (;;) {
		pos += delimiter.length;
		if (bytes[pos] === 45 && bytes[pos + 1] === 45) break;
		pos += 2;
		const head_end = index_of(bytes, header_end, pos);
		if (head_end === -1) throw new TypeError('Invalid multipart body');
		const head = decoder.decode(bytes.subarray(pos, head_end));
		const next = index_of(bytes, delimiter, head_end + 4);
		if (next === -1) throw new TypeError('Invalid multipart body');
		const content = bytes.slice(head_end + 4, next - 2);
		/** @type {Record<string, string>} */
		const headers = {};
		for (const line of head.split('\r\n')) {
			const colon = line.indexOf(':');
			if (colon > 0) headers[line.slice(0, colon).trim().toLowerCase()] = line.slice(colon + 1).trim();
		}
		const disposition = headers['content-disposition'] ?? '';
		const name = header_param(disposition, 'name') ?? '';
		const filename = header_param(disposition, 'filename');
		if (filename !== null) {
			form.append(name, new File([content], filename, { type: headers['content-type'] ?? '' }));
		} else {
			form.append(name, decoder.decode(content));
		}
		pos = next;
	}
	return form;
}

const BODY = Symbol('body');

/**
 * @param {any} init
 * @returns {{ stream: ReadableStream<Uint8Array> | null, type: string | null, source: any }}
 */
function extract_body(init) {
	if (init == null) return { stream: null, type: null, source: null };
	if (typeof init === 'string') {
		return { stream: stream_of(encoder.encode(init)), type: 'text/plain;charset=UTF-8', source: init };
	}
	if (init instanceof URLSearchParams || (typeof init === 'object' && init.constructor?.name === 'URLSearchParams')) {
		return {
			stream: stream_of(encoder.encode(init.toString())),
			type: 'application/x-www-form-urlencoded;charset=UTF-8',
			source: init.toString()
		};
	}
	if (init instanceof Blob) return { stream: init.stream(), type: init.type || null, source: init };
	if (init instanceof ArrayBuffer || ArrayBuffer.isView(init)) {
		const bytes = to_bytes(init).slice();
		return { stream: stream_of(bytes), type: null, source: bytes };
	}
	if (init instanceof FormData) {
		const { boundary, body } = encode_multipart(init);
		const stream = new ReadableStream({
			async start(controller) {
				controller.enqueue(await body);
				controller.close();
			}
		});
		return { stream, type: `multipart/form-data; boundary=${boundary}`, source: null };
	}
	if (typeof init.getReader === 'function') {
		if (!(init instanceof ReadableStream)) {
			const foreign = init.getReader();
			return {
				stream: new ReadableStream({
					async pull(controller) {
						const { done, value } = await foreign.read();
						if (done) controller.close();
						else controller.enqueue(to_bytes(value));
					},
					cancel: (reason) => foreign.cancel(reason)
				}),
				type: null,
				source: null
			};
		}
		return { stream: init, type: null, source: null };
	}
	return extract_body(String(init));
}

class Body {
	/** @type {ReadableStream<Uint8Array> | null} */
	[BODY] = null;
	#used = false;

	get body() {
		return this[BODY];
	}

	get bodyUsed() {
		return this.#used || (this[BODY] !== null && this[BODY].locked);
	}

	async #consume() {
		if (this.bodyUsed) throw new TypeError('Body has already been consumed');
		this.#used = true;
		return this[BODY] ? read_all(this[BODY]) : new Uint8Array();
	}

	async arrayBuffer() {
		return (await this.#consume()).buffer;
	}

	async bytes() {
		return this.#consume();
	}

	async text() {
		return decoder.decode(await this.#consume());
	}

	async json() {
		return JSON.parse(await this.text());
	}

	async blob() {
		const type = /** @type {any} */ (this).headers.get('content-type') ?? '';
		return new Blob([await this.#consume()], { type });
	}

	async formData() {
		const type = /** @type {any} */ (this).headers.get('content-type') ?? '';
		const bytes = await this.#consume();
		if (/^multipart\/form-data/i.test(type)) {
			const boundary = header_param(type, 'boundary');
			if (!boundary) throw new TypeError('Missing multipart boundary');
			return decode_multipart(bytes, boundary);
		}
		if (/^application\/x-www-form-urlencoded/i.test(type)) {
			const form = new FormData();
			for (const [k, v] of new URLSearchParams(decoder.decode(bytes))) form.append(k, v);
			return form;
		}
		throw new TypeError(`Could not parse content as FormData (content-type: ${type || 'none'})`);
	}
}

/** @param {Body} from */
function tee_body(from) {
	const stream = from[BODY];
	if (!stream) return null;
	if (from.bodyUsed) throw new TypeError('Body has already been consumed');
	const [a, b] = stream.tee();
	from[BODY] = a;
	return b;
}

const METHODS = ['DELETE', 'GET', 'HEAD', 'OPTIONS', 'POST', 'PUT', 'PATCH'];

export class Request extends Body {
	#url;
	#method;
	#headers;
	#signal;
	#init;

	/** @param {any} input @param {any} [init] */
	constructor(input, init = {}) {
		super();
		/** @type {any} */
		let base = {};
		if (input instanceof Request) {
			base = input;
			this.#url = input.url;
		} else if (input && typeof input === 'object' && typeof input.url === 'string' && 'method' in input) {
			base = input;
			this.#url = new URL(input.url).href;
		} else {
			this.#url = new URL(String(input)).href;
		}
		const method = String(init.method ?? base.method ?? 'GET');
		this.#method = METHODS.includes(method.toUpperCase()) ? method.toUpperCase() : method;
		this.#headers = new Headers(init.headers ?? base.headers);
		this.#signal = init.signal ?? base.signal ?? new AbortController().signal;
		this.#init = {
			credentials: init.credentials ?? base.credentials ?? 'same-origin',
			mode: init.mode ?? base.mode ?? 'cors',
			redirect: init.redirect ?? base.redirect ?? 'follow',
			cache: init.cache ?? base.cache ?? 'default',
			referrer: init.referrer ?? base.referrer ?? 'about:client',
			referrerPolicy: init.referrerPolicy ?? base.referrerPolicy ?? '',
			integrity: init.integrity ?? base.integrity ?? '',
			keepalive: init.keepalive ?? base.keepalive ?? false,
			duplex: init.duplex ?? base.duplex ?? 'half'
		};
		if (init.body != null) {
			if (this.#method === 'GET' || this.#method === 'HEAD') {
				throw new TypeError('Request with GET/HEAD method cannot have body.');
			}
			const { stream, type } = extract_body(init.body);
			this[BODY] = stream;
			if (type && !this.#headers.has('content-type')) this.#headers.set('content-type', type);
		} else if (base instanceof Request && init.body === undefined) {
			this[BODY] = base[BODY];
		} else if (base.body && init.body === undefined) {
			this[BODY] = extract_body(base.body).stream;
		}
	}

	get url() {
		return this.#url;
	}

	get method() {
		return this.#method;
	}

	get headers() {
		return this.#headers;
	}

	get signal() {
		return this.#signal;
	}

	get credentials() {
		return this.#init.credentials;
	}

	get mode() {
		return this.#init.mode;
	}

	get redirect() {
		return this.#init.redirect;
	}

	get cache() {
		return this.#init.cache;
	}

	get referrer() {
		return this.#init.referrer;
	}

	get referrerPolicy() {
		return this.#init.referrerPolicy;
	}

	get integrity() {
		return this.#init.integrity;
	}

	get keepalive() {
		return this.#init.keepalive;
	}

	get duplex() {
		return this.#init.duplex;
	}

	get destination() {
		return '';
	}

	clone() {
		const copy = new Request(this.#url, {
			...this.#init,
			method: this.#method,
			headers: this.#headers,
			signal: this.#signal
		});
		copy[BODY] = tee_body(this);
		return copy;
	}

	get [Symbol.toStringTag]() {
		return 'Request';
	}
}

export const NULL_BODY_STATUSES = [101, 103, 204, 205, 304];
const REDIRECT_STATUSES = [301, 302, 303, 307, 308];

export class Response extends Body {
	#status;
	#status_text;
	#headers;
	#type = 'default';
	#url = '';
	#redirected = false;

	/** @param {any} [body] @param {{ status?: number, statusText?: string, headers?: any }} [init] */
	constructor(body = null, init = {}) {
		super();
		const status = init.status ?? 200;
		if (status < 200 || status > 599) {
			throw new RangeError(`init["status"] must be in the range of 200 to 599, inclusive.`);
		}
		this.#status = status;
		this.#status_text = String(init.statusText ?? '');
		this.#headers = new Headers(init.headers);
		if (body != null) {
			if (NULL_BODY_STATUSES.includes(status)) {
				throw new TypeError(`Response with null body status cannot have body`);
			}
			const { stream, type } = extract_body(body);
			this[BODY] = stream;
			if (type && !this.#headers.has('content-type')) this.#headers.set('content-type', type);
		}
	}

	/** @param {any} data @param {{ status?: number, statusText?: string, headers?: any }} [init] */
	static json(data, init = {}) {
		const text = JSON.stringify(data);
		if (text === undefined) throw new TypeError('Value is not JSON serializable');
		const headers = new Headers(init.headers);
		if (!headers.has('content-type')) headers.set('content-type', 'application/json');
		return new Response(text, { ...init, headers });
	}

	/** @param {string | URL} url @param {number} [status] */
	static redirect(url, status = 302) {
		if (!REDIRECT_STATUSES.includes(status)) throw new RangeError('Invalid status code');
		return new Response(null, { status, headers: { location: new URL(String(url)).href } });
	}

	static error() {
		const response = new Response(null, { status: 200 });
		response.#status = 0;
		response.#type = 'error';
		return response;
	}

	get status() {
		return this.#status;
	}

	get statusText() {
		return this.#status_text;
	}

	get ok() {
		return this.#status >= 200 && this.#status <= 299;
	}

	get headers() {
		return this.#headers;
	}

	get type() {
		return this.#type;
	}

	get url() {
		return this.#url;
	}

	get redirected() {
		return this.#redirected;
	}

	clone() {
		const copy = new Response(null, {
			status: this.#status === 0 ? 200 : this.#status,
			statusText: this.#status_text,
			headers: this.#headers
		});
		copy.#status = this.#status;
		copy.#type = this.#type;
		copy.#url = this.#url;
		copy.#redirected = this.#redirected;
		copy[BODY] = tee_body(this);
		return copy;
	}

	/** @param {Response} response @param {string} url @param {boolean} redirected */
	static _from_fetch(response, url, redirected) {
		response.#url = url;
		response.#redirected = redirected;
		response.#type = 'basic';
		return response;
	}

	get [Symbol.toStringTag]() {
		return 'Response';
	}
}

/**
 * Buffers the request and response bodies.
 *
 * @param {(url: string, init: any) => Promise<any>} native
 */
export function create_fetch(native) {
	/** @param {any} input @param {any} [init] */
	return async function fetch(input, init) {
		const request = new Request(input, init);
		if (request.signal.aborted) throw request.signal.reason ?? new DOMException('Aborted', 'AbortError');
		const body = request.body ? await request.bytes() : undefined;
		/** @type {Record<string, string>} */
		const headers = {};
		request.headers.forEach((v, k) => {
			headers[k] = k in headers ? `${headers[k]}, ${v}` : v;
		});
		const res = await native(request.url, {
			method: request.method,
			headers,
			body,
			redirect: request.redirect,
			signal: request.signal
		});
		const bytes = new Uint8Array(await res.arrayBuffer());
		/** @type {[string, string][]} */
		const pairs = [];
		res.headers.forEach((/** @type {string} */ v, /** @type {string} */ k) => {
			if (k.toLowerCase() !== 'set-cookie') pairs.push([k, v]);
		});
		for (const c of typeof res.headers.getSetCookie === 'function' ? res.headers.getSetCookie() : []) {
			pairs.push(['set-cookie', c]);
		}
		const null_body = NULL_BODY_STATUSES.includes(res.status) || request.method === 'HEAD';
		const response = new Response(null_body ? null : bytes, {
			status: res.status,
			statusText: res.statusText,
			headers: pairs
		});
		return Response._from_fetch(response, res.url || request.url, !!res.redirected);
	};
}

class TextEncoderStreamImpl extends TransformStream {
	constructor() {
		super({ transform: (chunk, controller) => controller.enqueue(encoder.encode(String(chunk))) });
	}

	get encoding() {
		return 'utf-8';
	}
}

class TextDecoderStreamImpl extends TransformStream {
	/** @param {string} [label] @param {{ fatal?: boolean, ignoreBOM?: boolean }} [options] */
	constructor(label = 'utf-8', options = {}) {
		const stream_decoder = new TextDecoder(label, options);
		super({
			transform(chunk, controller) {
				const text = stream_decoder.decode(to_bytes(chunk), { stream: true });
				if (text) controller.enqueue(text);
			},
			flush(controller) {
				const text = stream_decoder.decode();
				if (text) controller.enqueue(text);
			}
		});
	}

	get encoding() {
		return 'utf-8';
	}
}

export function install() {
	/** @type {any} */
	const g = globalThis;
	const native_fetch = typeof g.fetch === 'function' ? g.fetch.bind(g) : null;
	Object.assign(g, {
		ReadableStream,
		WritableStream,
		TransformStream,
		ByteLengthQueuingStrategy,
		CountQueuingStrategy,
		TextEncoderStream: TextEncoderStreamImpl,
		TextDecoderStream: TextDecoderStreamImpl,
		Blob,
		File,
		FormData,
		Headers,
		Request,
		Response
	});
	if (native_fetch) g.fetch = create_fetch(native_fetch);
	g.structuredClone ??= (/** @type {any} */ value) => structured_clone(value, new Map());
}

/** @param {any} value @param {Map<any, any>} seen @returns {any} */
function structured_clone(value, seen) {
	if (typeof value !== 'object' || value === null) {
		if (typeof value === 'function' || typeof value === 'symbol') {
			throw new DOMException(`${String(value)} could not be cloned.`, 'DataCloneError');
		}
		return value;
	}
	if (seen.has(value)) return seen.get(value);
	if (value instanceof Date) return new Date(value.getTime());
	if (value instanceof RegExp) return new RegExp(value.source, value.flags);
	if (value instanceof ArrayBuffer) return value.slice(0);
	if (ArrayBuffer.isView(value)) {
		const C = /** @type {any} */ (value).constructor;
		return new C(/** @type {any} */ (value).slice?.() ?? new Uint8Array(value.buffer.slice(0)));
	}
	if (value instanceof Map) {
		const out = new Map();
		seen.set(value, out);
		for (const [k, v] of value) out.set(structured_clone(k, seen), structured_clone(v, seen));
		return out;
	}
	if (value instanceof Set) {
		const out = new Set();
		seen.set(value, out);
		for (const v of value) out.add(structured_clone(v, seen));
		return out;
	}
	if (value instanceof Error) {
		const out = new /** @type {any} */ (value.constructor)(value.message);
		seen.set(value, out);
		out.stack = value.stack;
		if ('cause' in value) out.cause = structured_clone(value.cause, seen);
		return out;
	}
	const out = Array.isArray(value) ? [] : {};
	seen.set(value, out);
	for (const key of Object.keys(value)) /** @type {any} */ (out)[key] = structured_clone(value[key], seen);
	return out;
}
