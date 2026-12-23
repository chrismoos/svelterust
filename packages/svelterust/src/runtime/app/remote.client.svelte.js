import { onDestroy } from 'svelte';
import { createAttachmentKey } from 'svelte/attachments';
import { createSubscriber } from 'svelte/reactivity';
import { HttpError, Redirect } from '../kit.js';
import { native_fetch } from '../client/fetcher.js';
import { goto, refreshAll } from '../client/client.js';
import { base } from './paths.js';
import { fields, form_input, run_schema } from './remote-fields.js';
import { with_value } from './form-data.js';
import { decode } from '../transport.js';
import { prerender_url } from '../shared.js';

/** @type {Map<string, Query>} */
const queries = new Map();

/** @param {string} id @param {any} arg */
function key(id, arg) {
	return `${id}|${arg === undefined ? '' : JSON.stringify(arg)}`;
}

function seed() {
	return /** @type {Record<string, any>} */ (/** @type {any} */ (globalThis).__svelterust_remote ?? {});
}

/**
 * Returns whether there were any values.
 *
 * @param {Record<string, any> | undefined} refreshes
 */
function apply_refreshes(refreshes) {
	const entries = Object.entries(refreshes ?? {});
	for (const [k, value] of entries) queries.get(k)?.set(decode(value));
	return entries.length > 0;
}

/** @param {Response} res */
async function parse_body(res) {
	let body;
	try {
		body = await res.json();
	} catch {
		throw new HttpError(res.status, { message: res.statusText || `Error: ${res.status}` });
	}
	const refreshed = apply_refreshes(body.refreshes);
	if (body.type === 'redirect') {
		await goto(body.location);
		throw new Redirect(body.status, body.location);
	}
	if (body.type === 'error') throw new HttpError(body.status ?? res.status, body.error);
	return { result: decode(body.result), refreshed };
}

/** @param {Response} res */
async function parse(res) {
	return (await parse_body(res)).result;
}

/** @param {string} id @param {any} arg */
function remote_get(id, arg) {
	const payload = arg === undefined ? '' : `?payload=${encodeURIComponent(JSON.stringify(arg))}`;
	return native_fetch(`${base}/_app/remote/${id}${payload}`, { headers: { accept: 'application/json' } }).then(parse);
}

class Query {
	/** @type {Promise<any>} */
	#promise;
	#id;
	#arg;
	#get;

	/** @param {string} id @param {any} arg @param {(id: string, arg: any) => Promise<any>} get */
	constructor(id, arg, get) {
		this.#id = id;
		this.#arg = arg;
		this.#get = get;
		const seeded = seed();
		const k = key(id, arg);
		const has_seed = k in seeded;
		const value = has_seed ? decode(seeded[k]) : undefined;
		delete seeded[k];
		// Templates cannot write to state while they render, so the initial values go through the
		// declarations.
		this.current = $state.raw(/** @type {any} */ (value));
		this.error = $state.raw(/** @type {any} */ (undefined));
		this.loading = $state(!has_seed);
		this.version = $state(0);
		this.#promise = has_seed ? Promise.resolve(value) : this.#request();
	}

	#request() {
		const promise = this.#get(this.#id, this.#arg).then(
			(value) => {
				this.current = value;
				this.error = undefined;
				this.loading = false;
				return value;
			},
			(error) => {
				this.error = error;
				this.loading = false;
				throw error;
			}
		);
		promise.catch(() => {});
		return promise;
	}

	/**
	 * `await` reads `then` synchronously, so reading `version` here makes a template rerun after a
	 * refresh.
	 */
	get then() {
		this.version;
		const promise = this.#promise;
		return (/** @type {any} */ onfulfilled, /** @type {any} */ onrejected) => promise.then(onfulfilled, onrejected);
	}

	/** @param {(reason: any) => any} onrejected */
	catch(onrejected) {
		return this.#promise.catch(onrejected);
	}

	/** @param {() => void} onfinally */
	finally(onfinally) {
		return this.#promise.finally(onfinally);
	}

	async refresh() {
		this.loading = true;
		const promise = this.#request();
		await promise.catch(() => {});
		this.#promise = promise;
		this.version++;
	}

	/** @param {any} value */
	set(value) {
		this.current = value;
		this.error = undefined;
		this.loading = false;
		this.#promise = Promise.resolve(value);
		this.version++;
	}
}

/** @type {any} */ (globalThis).__svelterust_refresh_queries = () => Promise.all([...queries.values()].map((q) => q.refresh()));

/**
 * @param {string} id
 * @param {(id: string, arg: any) => Promise<any>} [get]
 */
export function query(id, get = remote_get) {
	return (/** @type {any} */ arg) => {
		const k = key(id, arg);
		let q = queries.get(k);
		if (!q) {
			q = new Query(id, arg, get);
			queries.set(k, q);
		}
		return q;
	};
}

/** @param {string} id */
export function query_batch(id) {
	/** @type {{ arg: any, resolve: (v: any) => void, reject: (e: any) => void }[] | null} */
	let pending = null;
	const flush = () => {
		const items = /** @type {NonNullable<typeof pending>} */ (pending);
		pending = null;
		remote_get(id, items.map((i) => i.arg)).then(
			(/** @type {any[]} */ results) => items.forEach((item, i) => item.resolve(results[i])),
			(error) => items.forEach((item) => item.reject(error))
		);
	};
	return query(id, (_, arg) => {
		return new Promise((resolve, reject) => {
			if (!pending) {
				pending = [];
				setTimeout(flush, 0);
			}
			pending.push({ arg, resolve, reject });
		});
	});
}

/** @param {string} id */
export function prerender(id) {
	return query(id, (_, arg) =>
		native_fetch(prerender_url(base, id, arg), { headers: { accept: 'application/json' } }).then(parse)
	);
}

/** @param {string} id */
export function command(id) {
	return (/** @type {any} */ arg) => {
		/** @type {Query[]} */
		const updates = [];
		const result = /** @type {Promise<any> & { updates: (...q: Query[]) => Promise<any> }} */ (
			native_fetch(`${base}/_app/remote/${id}`, {
				method: 'POST',
				headers: { 'content-type': 'application/json', accept: 'application/json' },
				body: JSON.stringify(arg === undefined ? {} : { payload: arg })
			})
				.then(parse)
				.then(async (value) => {
					await Promise.all(updates.map((q) => q.refresh()));
					return value;
				})
		);
		result.updates = (...qs) => {
			updates.push(...qs);
			return result;
		};
		return result;
	};
}

class FormState {
	/** @param {string} id */
	constructor(id) {
		const seeded = /** @type {any} */ (globalThis).__svelterust_remote_form;
		const own = seeded?.id === id ? seeded : null;
		const initial = own?.result;
		this.result = $state.raw(/** @type {any} */ (initial?.type === 'success' ? decode(initial.data) : undefined));
		this.failure = $state.raw(/** @type {any} */ (initial?.type === 'failure' ? decode(initial.data) : undefined));
		this.issues = $state.raw(/** @type {import('./remote-fields.js').Issue[]} */ (initial?.type === 'invalid' ? initial.issues : []));
		this.input = $state.raw(/** @type {Record<string, any>} */ (own?.input ?? {}));
		this.pending = $state(0);
	}
}

/** @type {Map<string, FormState>} */
const keyed_states = new Map();

/**
 * @typedef {{
 *   callback: ((opts: { form: HTMLFormElement, data: FormData, submit: () => Promise<void> }) => any) | null,
 *   schema: any,
 *   typed?: boolean,
 * }} FormOptions
 */

/**
 * @param {string} id
 * @param {FormState} state
 * @param {FormOptions} options
 * @param {HTMLFormElement} form_element
 * @param {HTMLElement | null} submitter
 */
async function submit_remote_form(id, state, options, form_element, submitter) {
	const data = new FormData(form_element, /** @type {any} */ (submitter));
	const input = form_input(data, options.typed);
	state.input = input;
	if (options.schema) {
		const issues = await run_schema(options.schema, input);
		if (issues.length) {
			state.issues = issues;
			return;
		}
	}
	const submit = async () => {
		state.pending++;
		try {
			const multipart = form_element.enctype === 'multipart/form-data';
			const res = await native_fetch(`${base}/_app/remote/${id}`, {
				method: 'POST',
				headers: multipart
					? { accept: 'application/json' }
					: { accept: 'application/json', 'content-type': 'application/x-www-form-urlencoded' },
				body: multipart ? data : new URLSearchParams(/** @type {any} */ (data))
			});
			const { result, refreshed } = await parse_body(res);
			if (result.type === 'success') {
				state.result = result.data;
				state.failure = undefined;
				state.issues = [];
				state.input = {};
				form_element.reset();
				if (!refreshed) await refreshAll();
			} else if (result.type === 'invalid') {
				state.issues = result.issues;
				state.failure = undefined;
			} else {
				state.failure = result.data;
				state.issues = [];
			}
		} finally {
			state.pending--;
		}
	};
	if (options.callback) await options.callback({ form: form_element, data, submit });
	else await submit();
}

/**
 * Only `method`, `action` and the enhancement are enumerable, so spreading the form sets nothing
 * else.
 *
 * @param {string} id
 * @param {FormState} [shared]
 * @param {FormOptions} [options]
 */
export function form(id, shared, options = { callback: null, schema: null }) {
	const state = shared ?? new FormState(id);
	/** @type {HTMLFormElement | null} */
	let element = null;

	/** @param {HTMLFormElement} form_element */
	const attach = (form_element) => {
		element = form_element;
		/** @param {SubmitEvent} event */
		const onsubmit = (event) => {
			event.preventDefault();
			submit_remote_form(id, state, options, form_element, /** @type {HTMLElement | null} */ (event.submitter));
		};
		form_element.addEventListener('submit', onsubmit);
		return () => {
			form_element.removeEventListener('submit', onsubmit);
			if (element === form_element) element = null;
		};
	};

	const action = `?__remote=${encodeURIComponent(id)}`;
	const object = { method: 'POST', action, [createAttachmentKey()]: attach };

	const button_attach = (/** @type {HTMLButtonElement} */ button) => {
		/** @param {MouseEvent} event */
		const onclick = (event) => {
			if (!button.form) return;
			event.preventDefault();
			submit_remote_form(id, state, options, button.form, button);
		};
		button.addEventListener('click', onclick);
		return () => button.removeEventListener('click', onclick);
	};

	Object.defineProperties(object, {
		result: { get: () => state.result },
		failure: { get: () => state.failure },
		pending: { get: () => state.pending },
		fields: {
			value: fields({
				input: () => state.input,
				issues: () => state.issues,
				set: (name, value) =>
					(state.input = options.typed ? with_value(state.input, name, value) : { ...state.input, [name]: value }),
				typed: options.typed
			})
		},
		enhance: { value: (/** @type {FormOptions['callback']} */ callback) => form(id, state, { ...options, callback }) },
		preflight: { value: (/** @type {any} */ schema) => form(id, state, { ...options, schema }) },
		validate: {
			value: async () => {
				if (!options.schema || !element) return;
				state.input = form_input(new FormData(element), options.typed);
				state.issues = await run_schema(options.schema, state.input);
			}
		},
		for: {
			/** @param {string | number} key */
			value: (key) => {
				const k = `${id}|${key}`;
				let keyed = keyed_states.get(k);
				if (!keyed) {
					keyed = new FormState(id);
					keyed_states.set(k, keyed);
				}
				return form(id, keyed, options);
			}
		},
		buttonProps: {
			get: () => ({ type: 'submit', formmethod: 'POST', formaction: action, [createAttachmentKey()]: button_attach })
		}
	});
	return object;
}

const RETRY_BASE_MS = 250;
const RETRY_MAX_MS = 10_000;
/** Keeps many tabs from reconnecting at the same time. */
const RETRY_JITTER = 0.2;

/** @param {number} attempt */
function retry_delay(attempt) {
	const delay = Math.min(RETRY_BASE_MS * 2 ** attempt, RETRY_MAX_MS);
	return Math.max(0, Math.round(delay * (1 + (Math.random() * 2 - 1) * RETRY_JITTER)));
}

/** @param {ReadableStreamDefaultReader<Uint8Array>} reader */
async function* read_events(reader) {
	const decoder = new TextDecoder();
	let buffer = '';
	while (true) {
		const { value, done } = await reader.read();
		if (done) return;
		buffer += decoder.decode(value, { stream: true }).replace(/\r\n?/g, '\n');
		let end;
		while ((end = buffer.indexOf('\n\n')) !== -1) {
			const block = buffer.slice(0, end);
			buffer = buffer.slice(end + 2);
			const data = block
				.split('\n')
				.filter((line) => line.startsWith('data:'))
				.map((line) => line.slice(5).replace(/^ /, ''))
				.join('\n');
			if (data) yield JSON.parse(data);
		}
	}
}

/**
 * Each loop starts with the latest value.
 *
 * @template T
 */
class Fanout {
	/** @type {Set<{ queue: T[], wake: (() => void) | null }>} */
	#listeners = new Set();
	#closed = false;
	/** @type {any} */
	#error = undefined;

	/** @param {T} value */
	push(value) {
		for (const l of this.#listeners) {
			l.queue.push(value);
			l.wake?.();
		}
	}

	/** @param {any} [error] */
	close(error) {
		this.#closed = true;
		this.#error = error;
		for (const l of this.#listeners) l.wake?.();
	}

	reopen() {
		this.#closed = false;
		this.#error = undefined;
	}

	/** @param {{ value: T } | undefined} initial @returns {AsyncGenerator<T>} */
	async *subscribe(initial) {
		/** @type {{ queue: T[], wake: (() => void) | null }} */
		const listener = { queue: initial ? [initial.value] : [], wake: null };
		this.#listeners.add(listener);
		try {
			while (true) {
				if (listener.queue.length) {
					yield /** @type {T} */ (listener.queue.shift());
					continue;
				}
				if (this.#closed) {
					if (this.#error !== undefined) throw this.#error;
					return;
				}
				await new Promise((resolve) => (listener.wake = () => resolve(undefined)));
				listener.wake = null;
			}
		} finally {
			this.#listeners.delete(listener);
		}
	}
}

/** @type {Map<string, LiveQuery>} */
const live_queries = new Map();

/**
 * Stays connected while the page reads it. An error from the server ends it until `reconnect()`.
 */
class LiveQuery {
	#id;
	#arg;
	/** @type {(() => void) | null} */
	#interrupt = null;
	#attempt = 0;
	#readers = 0;
	/** @type {Fanout<any>} */
	#fanout = new Fanout();
	/** @type {Promise<any>} */
	#first;
	/** @type {((value: any) => void) | null} */
	#resolve_first = null;
	/** @type {((error: any) => void) | null} */
	#reject_first = null;
	#subscribe;

	/** @param {string} id @param {any} arg */
	constructor(id, arg) {
		this.#id = id;
		this.#arg = arg;
		const seeded = seed();
		const k = key(id, arg);
		const has_seed = k in seeded;
		const value = has_seed ? decode(seeded[k]) : undefined;
		delete seeded[k];
		this.current = $state.raw(/** @type {any} */ (value));
		this.error = $state.raw(/** @type {any} */ (undefined));
		this.loading = $state(!has_seed);
		this.ready = $state(has_seed);
		this.connected = $state(false);
		this.done = $state(false);
		this.version = $state(0);
		this.#first = has_seed
			? Promise.resolve(value)
			: new Promise((resolve, reject) => {
					this.#resolve_first = resolve;
					this.#reject_first = reject;
				});
		this.#first.catch(() => {});
		this.#subscribe = createSubscriber(() => {
			this.#readers++;
			this.#start();
			return () => {
				if (--this.#readers === 0) queueMicrotask(() => this.#readers === 0 && this.#stop());
			};
		});
	}

	/** Reading inside an effect keeps the stream open. */
	track() {
		this.#subscribe();
		if (typeof window !== 'undefined' && !this.#interrupt && !this.done) this.#start();
	}

	#start() {
		if (this.#interrupt || this.done || typeof window === 'undefined') return;
		this.#run();
	}

	#stop() {
		this.#interrupt?.();
	}

	async #run() {
		let stopped = false;
		while (!stopped && !this.done) {
			const controller = new AbortController();
			/** @type {(() => void) | null} */
			let wake = null;
			this.#interrupt = () => {
				stopped = true;
				controller.abort();
				wake?.();
			};
			try {
				await this.#stream(controller.signal);
				this.done = true;
				this.#fanout.close();
			} catch (error) {
				if (controller.signal.aborted) break;
				if (error instanceof HttpError || !this.ready) {
					this.#fail(error);
					break;
				}
				if (typeof navigator !== 'undefined' && !navigator.onLine) break;
				await new Promise((resolve) => {
					wake = () => resolve(undefined);
					setTimeout(wake, retry_delay(this.#attempt++));
				});
			} finally {
				this.connected = false;
			}
		}
		this.#interrupt = null;
	}

	/** @param {AbortSignal} signal */
	async #stream(signal) {
		const payload = this.#arg === undefined ? '' : `?payload=${encodeURIComponent(JSON.stringify(this.#arg))}`;
		const res = await native_fetch(`${base}/_app/remote/${this.#id}${payload}`, {
			headers: { accept: 'text/event-stream' },
			signal
		});
		if (!res.ok || !res.headers.get('content-type')?.includes('text/event-stream') || !res.body) {
			await parse(res);
			throw new HttpError(500, { message: 'Invalid live query response' });
		}
		const reader = res.body.getReader();
		try {
			this.connected = true;
			this.#attempt = 0;
			for await (const event of read_events(reader)) {
				if (event.type === 'result') {
					this.set(decode(event.result));
				} else if (event.type === 'redirect') {
					await goto(event.location);
					throw new Redirect(event.status ?? 307, event.location);
				} else {
					throw new HttpError(event.status ?? 500, event.error);
				}
			}
		} finally {
			reader.cancel().catch(() => {});
		}
	}

	/** @param {any} value */
	set(value) {
		this.current = value;
		this.error = undefined;
		this.loading = false;
		this.ready = true;
		if (this.#resolve_first) {
			this.#resolve_first(value);
			this.#resolve_first = this.#reject_first = null;
		} else {
			this.#first = Promise.resolve(value);
			this.version++;
		}
		this.#fanout.push(value);
	}

	/** @param {any} error */
	#fail(error) {
		this.error = error instanceof HttpError ? error.body : { message: String(error?.message ?? error) };
		this.loading = false;
		this.done = true;
		if (this.#reject_first) {
			this.#reject_first(error);
			this.#resolve_first = this.#reject_first = null;
		} else {
			this.#first = Promise.reject(error);
			this.#first.catch(() => {});
			this.version++;
		}
		this.#fanout.close(error);
	}

	async reconnect() {
		this.#interrupt?.();
		await Promise.resolve();
		this.done = false;
		this.#attempt = 0;
		this.#fanout.reopen();
		this.#run();
	}

	get then() {
		this.version;
		this.track();
		const promise = this.#first;
		return (/** @type {any} */ onfulfilled, /** @type {any} */ onrejected) => promise.then(onfulfilled, onrejected);
	}

	/** @param {(reason: any) => any} onrejected */
	catch(onrejected) {
		this.track();
		return this.#first.catch(onrejected);
	}

	/** @param {() => void} onfinally */
	finally(onfinally) {
		this.track();
		return this.#first.finally(onfinally);
	}

	[Symbol.asyncIterator]() {
		this.track();
		return this.#fanout.subscribe(this.ready && this.error === undefined ? { value: this.current } : undefined);
	}
}

/** @param {LiveQuery} q */
function live_view(q) {
	return {
		get current() {
			q.track();
			return q.current;
		},
		get error() {
			q.track();
			return q.error;
		},
		get loading() {
			q.track();
			return q.loading;
		},
		get ready() {
			q.track();
			return q.ready;
		},
		get connected() {
			q.track();
			return q.connected;
		},
		get done() {
			q.track();
			return q.done;
		},
		get then() {
			return q.then;
		},
		catch: (/** @type {any} */ f) => q.catch(f),
		finally: (/** @type {any} */ f) => q.finally(f),
		reconnect: () => q.reconnect(),
		[Symbol.asyncIterator]: () => q[Symbol.asyncIterator]()
	};
}

/** @param {string} id */
export function query_live(id) {
	return (/** @type {any} */ arg) => {
		const k = key(id, arg);
		let q = live_queries.get(k);
		if (!q) {
			q = new LiveQuery(id, arg);
			live_queries.set(k, q);
		}
		return live_view(q);
	};
}

const CLOSE_NORMAL = 1000;
/** Close codes from this offset include an HTTP status. */
const CLOSE_HTTP_BASE = 4000;
const CLOSE_APP_MAX = 4999;

/**
 * Reconnects after a lost connection, but not after the function returns or fails with `error()`.
 */
class RemoteSocket {
	#url;
	/** @type {WebSocket | null} */
	#ws = null;
	#attempt = 0;
	#closed = false;
	/** @type {ReturnType<typeof setTimeout> | null} */
	#timer = null;
	/** @type {any[]} */
	#outbox = [];
	/** @type {Set<(message: any) => void>} */
	#handlers = new Set();
	/** @type {Fanout<any>} */
	#fanout = new Fanout();

	/** @param {string} id @param {any} arg */
	constructor(id, arg) {
		const payload = arg === undefined ? '' : `?payload=${encodeURIComponent(JSON.stringify(arg))}`;
		const url = new URL(`${base}/_app/remote/${id}${payload}`, location.href);
		url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
		this.#url = url.href;
		/** @type {'connecting' | 'open' | 'closed'} */
		this.status = $state('connecting');
		this.current = $state.raw(/** @type {any} */ (undefined));
		this.error = $state.raw(/** @type {any} */ (undefined));
		this.#open();
	}

	get connected() {
		return this.status === 'open';
	}

	#open() {
		if (this.#closed) return;
		this.status = 'connecting';
		const ws = new WebSocket(this.#url);
		ws.binaryType = 'arraybuffer';
		this.#ws = ws;
		ws.onopen = () => {
			this.#attempt = 0;
			this.error = undefined;
			this.status = 'open';
			for (const message of this.#outbox.splice(0)) ws.send(message);
		};
		ws.onmessage = (event) => {
			const message = typeof event.data === 'string' ? JSON.parse(event.data) : new Uint8Array(event.data);
			this.current = message;
			for (const handler of this.#handlers) handler(message);
			this.#fanout.push(message);
		};
		ws.onclose = (event) => {
			if (this.#ws !== ws) return;
			this.#ws = null;
			if (this.#closed) return;
			if (event.code === CLOSE_NORMAL) {
				this.#finish();
			} else if (event.code > CLOSE_HTTP_BASE && event.code <= CLOSE_APP_MAX) {
				this.error = { status: event.code - CLOSE_HTTP_BASE, message: event.reason };
				this.#finish(new HttpError(event.code - CLOSE_HTTP_BASE, this.error));
			} else {
				this.status = 'connecting';
				this.#timer = setTimeout(() => this.#open(), retry_delay(this.#attempt++));
			}
		};
	}

	/** @param {any} [error] */
	#finish(error) {
		this.#closed = true;
		this.status = 'closed';
		this.#fanout.close(error);
	}

	/**
	 * Messages sent while connecting are queued.
	 *
	 * @param {any} message
	 */
	send(message) {
		if (this.#closed) throw new Error('The socket is closed');
		const frame = message instanceof Uint8Array || message instanceof ArrayBuffer ? message : JSON.stringify(message);
		if (this.#ws?.readyState === WebSocket.OPEN) this.#ws.send(frame);
		else this.#outbox.push(frame);
	}

	/** @param {(message: any) => void} handler */
	on(handler) {
		this.#handlers.add(handler);
		return () => this.#handlers.delete(handler);
	}

	reconnect() {
		if (this.#timer) clearTimeout(this.#timer);
		const ws = this.#ws;
		this.#ws = null;
		ws?.close();
		this.#closed = false;
		this.#attempt = 0;
		this.error = undefined;
		this.#fanout.reopen();
		this.#open();
	}

	close() {
		if (this.#timer) clearTimeout(this.#timer);
		const ws = this.#ws;
		this.#ws = null;
		ws?.close(CLOSE_NORMAL);
		this.#outbox = [];
		this.#finish();
	}

	[Symbol.asyncIterator]() {
		return this.#fanout.subscribe(undefined);
	}
}

/**
 * A socket that a component opens while it initializes closes with the component.
 *
 * @param {string} id
 */
export function socket(id) {
	return {
		connect: (/** @type {any} */ arg) => {
			const s = new RemoteSocket(id, arg);
			try {
				onDestroy(() => s.close());
			} catch {
				// Not in a component: the caller closes it.
			}
			return s;
		}
	};
}
