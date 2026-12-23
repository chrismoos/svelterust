import { HttpError, Redirect } from '../kit.js';
import { maybe_server_context, record_remote, render_fetch } from '../server/context.js';
import { fields } from './remote-fields.js';
import { decode } from '../transport.js';
import { prerender_url } from '../shared.js';

/** @param {string} id @param {any} arg */
function key(id, arg) {
	return `${id}|${arg === undefined ? '' : JSON.stringify(arg)}`;
}

/**
 * Records the result, so the browser does not request it again.
 *
 * @param {string} id
 * @param {boolean} [batched]
 * @param {boolean} [path_form] prerender functions put the argument in the path
 */
export function query(id, batched = false, path_form = false) {
	return (/** @type {any} */ arg) => {
		const fetch = render_fetch();
		const sent = batched ? [arg] : arg;
		const payload = sent === undefined ? '' : `?payload=${encodeURIComponent(JSON.stringify(sent))}`;
		const url = path_form ? prerender_url('', id, arg) : `/_app/remote/${id}${payload}`;
		const promise = fetch(url, { headers: { accept: 'application/json' } })
			.then((/** @type {Response} */ res) => res.json().then((body) => ({ res, body })))
			.then(({ res, body }) => {
				if (body.type === 'redirect') throw new Redirect(body.status, body.location);
				if (body.type === 'error') throw new HttpError(body.status ?? res.status, body.error);
				// The browser decodes the recorded value itself, so it is kept as Rust sent it.
				const raw = batched ? body.result[0] : body.result;
				record_remote(key(id, arg), raw);
				return decode(raw);
			});
		promise.catch(() => {});
		return {
			current: undefined,
			error: undefined,
			loading: true,
			then: (/** @type {any} */ a, /** @type {any} */ b) => promise.then(a, b),
			catch: (/** @type {any} */ b) => promise.catch(b),
			finally: (/** @type {any} */ f) => promise.finally(f),
			refresh: async () => {},
			set: () => {}
		};
	};
}

/** @param {string} id */
export const prerender = (id) => query(id, false, true);

/**
 * In-process calls are cheap, so each call is a batch of one. The result is recorded under the
 * single argument, where the browser looks for it.
 *
 * @param {string} id
 */
export function query_batch(id) {
	const batch = query(id, true);
	return (/** @type {any} */ arg) => batch(arg);
}

/** @param {string} id */
export function query_live(id) {
	const first = query(id);
	return (/** @type {any} */ arg) => {
		const q = first(arg);
		return {
			...q,
			ready: false,
			connected: false,
			done: false,
			reconnect: async () => {},
			async *[Symbol.asyncIterator]() {
				yield await q;
			}
		};
	};
}

/** @param {string} _id */
export function socket(_id) {
	return {
		connect: () => ({
			status: 'connecting',
			connected: false,
			current: undefined,
			error: undefined,
			send: () => {},
			on: () => () => {},
			reconnect: () => {},
			close: () => {},
			async *[Symbol.asyncIterator]() {}
		})
	};
}

/** @param {string} id */
export function command(id) {
	return () => {
		throw new Error(`Commands run in the browser: ${id} cannot be called while rendering on the server`);
	};
}

/**
 * Only `method` and `action` are enumerable, so spreading the form sets nothing else.
 *
 * @param {string} id
 * @param {any} [_shared]
 * @param {{ typed?: boolean }} [options] typed forms, in `*.remote.ts`, use SvelteKit's field names
 */
export function form(id, _shared, options = {}) {
	const own = () => {
		const r = maybe_server_context()?.remote_form;
		return r?.id === id ? r : null;
	};
	const result = () => own()?.result ?? null;
	const action = `?__remote=${encodeURIComponent(id)}`;
	const object = { method: 'POST', action };
	Object.defineProperties(object, {
		result: { get: () => (result()?.type === 'success' ? decode(result().data) : undefined) },
		failure: { get: () => (result()?.type === 'failure' ? decode(result().data) : undefined) },
		pending: { value: 0 },
		fields: {
			value: fields({
				input: () => own()?.input ?? {},
				issues: () => (result()?.type === 'invalid' ? result().issues : []),
				typed: options.typed
			})
		},
		enhance: { value: () => form(id, null, options) },
		preflight: { value: () => form(id, null, options) },
		validate: { value: async () => {} },
		for: { value: () => form(id, null, options) },
		buttonProps: { get: () => ({ type: 'submit', formmethod: 'POST', formaction: action }) }
	});
	return object;
}
