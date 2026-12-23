// Functions are registered under `<path under src>/<name>`, the id that Rust passes to
// `call_remote`.
import { AsyncLocalStorage } from '../../kit/async-hooks.js';
import { ActionFailure, HttpError, Redirect, ValidationError } from '../kit.js';
import { convert_form } from './form-data.js';
import { encode } from '../transport.js';
import { make_fetch } from '../server/fetch.js';

/** @type {any} */
const host = /** @type {any} */ (globalThis).__svelterust_host;

const REMOTE = Symbol('svelterust.remote');

/**
 * @typedef {'query' | 'query_batch' | 'command' | 'form' | 'prerender'} Kind
 * @typedef {{ kind: Kind, schema: any, fn: Function, id: string | null }} Definition
 * @typedef {{
 *   event: any,
 *   refreshes: Record<string, any>,
 *   cookies: string[],
 *   headers: Record<string, string>,
 * }} Call
 */

/** @type {AsyncLocalStorage<Call>} */
const storage = new AsyncLocalStorage();

/** @type {Map<string, Definition>} */
const registry = new Map();

export function getRequestEvent() {
	const call = storage.getStore();
	if (!call) {
		throw new Error('getRequestEvent can only be called while a remote function in a *.remote.ts file runs');
	}
	return call.event;
}

export function remote_fetch() {
	return storage.getStore()?.event.fetch ?? null;
}

/**
 * @param {Kind} kind
 * @param {any[]} args `(fn)`, `(schema, fn)` or, for prerender, `(schema, fn, options)`
 */
function split_args(kind, args) {
	if (typeof args[0] === 'function') return { schema: null, fn: args[0], options: args[1] };
	if (typeof args[1] !== 'function') throw new Error(`${kind} needs a function, after its schema when it has one`);
	return { schema: args[0] === 'unchecked' ? null : args[0], fn: args[1], options: args[2] };
}

/** @param {Kind} kind @param {any[]} args */
function define(kind, args) {
	const { schema, fn } = split_args(kind, args);
	/** @type {Definition} */
	const definition = { kind, schema, fn, id: null };
	/** @param {any} arg */
	const remote = (arg) => {
		if (kind === 'form') throw new Error('A remote form is submitted by the browser, not called');
		return server_call(definition, arg);
	};
	Object.defineProperty(remote, REMOTE, { value: definition });
	return remote;
}

/** @param {any[]} args */
export function query(...args) {
	return define('query', args);
}

/** @param {any[]} args */
query.batch = (...args) => define('query_batch', args);

/** @param {any[]} args */
export function command(...args) {
	return define('command', args);
}

/** @param {any[]} args */
export function form(...args) {
	return define('form', args);
}

/** @param {any[]} args */
export function prerender(...args) {
	return define('prerender', args);
}

/**
 * Issues become a 400, as in SvelteKit.
 *
 * @param {any} schema
 * @param {any} value
 */
async function validate(schema, value) {
	if (!schema) return { value };
	const result = await schema['~standard'].validate(value);
	if (!result.issues) return { value: result.value };
	return {
		issues: result.issues.map((/** @type {any} */ i) => ({
			message: i.message,
			path: (i.path ?? []).map((/** @type {any} */ p) => String(typeof p === 'object' ? p.key : p))
		}))
	};
}

/** @param {any} value */
async function validated_arg(/** @type {Definition} */ definition, value) {
	const out = await validate(definition.schema, value);
	if (out.issues) throw new HttpError(400, { message: 'Invalid argument', issues: out.issues });
	return out.value;
}

/** @param {string} id @param {any} arg */
function key(id, arg) {
	return `${id}|${arg === undefined ? '' : JSON.stringify(arg)}`;
}

/**
 * `refresh` and `set` send the new value with the response.
 *
 * @param {Definition} definition
 * @param {any} arg
 */
function server_call(definition, arg) {
	const run = async () => {
		const value = await validated_arg(definition, arg);
		if (definition.kind === 'query_batch') {
			const pick = await definition.fn([value]);
			return pick(value, 0);
		}
		return definition.fn(value);
	};
	const promise = run();
	promise.catch(() => {});
	const record = (/** @type {any} */ value) => {
		const call = storage.getStore();
		if (!call || !definition.id) return;
		call.refreshes[key(definition.id, arg)] = encode(value);
	};
	return {
		then: (/** @type {any} */ a, /** @type {any} */ b) => promise.then(a, b),
		catch: (/** @type {any} */ b) => promise.catch(b),
		finally: (/** @type {any} */ f) => promise.finally(f),
		refresh: async () => record(await run()),
		set: (/** @type {any} */ value) => record(value)
	};
}

/**
 * The client stubs use `kinds`, which the build reads from the source, so a mismatch is an error.
 *
 * @param {string} prefix
 * @param {Record<string, any>} module
 * @param {Record<string, Kind>} kinds
 */
export function register(prefix, module, kinds) {
	for (const [name, kind] of Object.entries(kinds)) {
		const definition = module[name]?.[REMOTE];
		if (!definition) {
			throw new Error(`${prefix}.remote: ${name} must be a remote function from $app/server`);
		}
		if (definition.kind !== kind) {
			throw new Error(
				`${prefix}.remote: ${name} is a ${definition.kind}, but the build read it as a ${kind}. Declare it as \`export const ${name} = ${definition.kind.replace('_', '.')}(...)\``
			);
		}
		definition.id = `${prefix}/${name}`;
		registry.set(definition.id, definition);
	}
	for (const [name, value] of Object.entries(module)) {
		if (value?.[REMOTE] && !(name in kinds)) {
			throw new Error(
				`${prefix}.remote: export ${name} must be declared as \`export const ${name} = ${value[REMOTE].kind.replace('_', '.')}(...)\``
			);
		}
	}
}

/**
 * SvelteKit's defaults: `httpOnly`, `secure`, `sameSite: 'lax'` and a required `path`.
 *
 * @param {Record<string, string>} jar the request's cookies, including any set earlier in it
 * @param {string[]} out serialized `set-cookie` values
 * @param {boolean} secure_default
 */
function cookies(jar, out, secure_default) {
	/** @param {string} name @param {string} value @param {Record<string, any>} opts */
	const serialize = (name, value, opts) => {
		if (!opts?.path) throw new Error('cookies.set and cookies.delete need a path, as in SvelteKit');
		const o = { httpOnly: true, secure: secure_default, sameSite: 'lax', ...opts };
		let s = `${name}=${encodeURIComponent(value)}; Path=${o.path}`;
		if (o.domain) s += `; Domain=${o.domain}`;
		if (o.maxAge !== undefined) s += `; Max-Age=${Math.floor(o.maxAge)}`;
		if (o.expires) s += `; Expires=${new Date(o.expires).toUTCString()}`;
		if (o.httpOnly) s += '; HttpOnly';
		if (o.secure) s += '; Secure';
		if (o.sameSite) s += `; SameSite=${String(o.sameSite).replace(/^./, (c) => c.toUpperCase())}`;
		return s;
	};
	return {
		get: (/** @type {string} */ name) => jar[name],
		getAll: () => Object.entries(jar).map(([name, value]) => ({ name, value })),
		serialize,
		set(/** @type {string} */ name, /** @type {string} */ value, /** @type {any} */ opts) {
			out.push(serialize(name, value, opts));
			jar[name] = value;
		},
		delete(/** @type {string} */ name, /** @type {any} */ opts) {
			out.push(serialize(name, '', { ...opts, maxAge: 0 }));
			delete jar[name];
		}
	};
}

/**
 * @typedef {{
 *   request_id: number,
 *   id: string,
 *   payload?: any,
 *   fields?: Record<string, string | string[]>,
 *   url: string,
 *   method: string,
 *   headers: [string, string][],
 *   cookies: [string, string][],
 *   secure_cookies: boolean,
 *   client_address: string,
 * }} RemoteInput
 */

/** @param {RemoteInput} input */
function make_event(input) {
	const url = new URL(input.url);
	/** @type {Call} */
	const call = { event: null, refreshes: {}, cookies: [], headers: {} };
	call.event = {
		url,
		params: {},
		route: { id: null },
		get request() {
			return new Request(url, { method: input.method, headers: input.headers });
		},
		cookies: cookies(Object.fromEntries(input.cookies), call.cookies, input.secure_cookies),
		locals: {},
		platform: {
			rust: {
				/** @param {string} name @param {any} [args] */
				async call(name, args) {
					const out = JSON.parse(await host.rust_call(input.request_id, name, JSON.stringify(args ?? null)));
					if (out.error) throw new Error(out.error);
					return out.value;
				}
			}
		},
		fetch: make_fetch(input.request_id, url, []),
		getClientAddress: () => input.client_address,
		setHeaders(/** @type {Record<string, string>} */ h) {
			for (const [name, value] of Object.entries(h)) {
				const lower = name.toLowerCase();
				if (lower === 'set-cookie') throw new Error('Use cookies.set() to set cookies');
				if (lower in call.headers) throw new Error(`"${name}" header is already set`);
				call.headers[lower] = value;
			}
		},
		isDataRequest: false,
		isSubRequest: false,
		isRemoteRequest: true
	};
	return call;
}

/** @param {any} e */
function failure(e) {
	if (e instanceof Redirect) return { type: 'redirect', status: e.status, location: e.location };
	if (e instanceof HttpError) return { type: 'error', status: e.status, error: e.body };
	return {
		type: 'unexpected',
		message: e instanceof Error ? e.message : String(e),
		stack: e instanceof Error ? (e.stack ?? '') : ''
	};
}

/**
 * `issue.email('Taken')` is an issue at `email`, and `issue('Wrong')` applies to the whole form.
 *
 * @param {string[]} path
 * @returns {any}
 */
function issue_builder(path = []) {
	const make = (/** @type {string} */ message) => ({ message, path });
	return new Proxy(make, {
		get(target, prop) {
			if (typeof prop === 'symbol') return undefined;
			return issue_builder([...path, prop]);
		}
	});
}

/** @param {any[]} issues */
function normalize_issues(issues) {
	return issues.map((i) => (typeof i === 'string' ? { message: i, path: [] } : { message: i.message, path: (i.path ?? []).map(String) }));
}

/** @param {RemoteInput} input */
export async function call_remote(input) {
	const definition = registry.get(input.id);
	if (!definition) return { type: 'error', status: 404, error: { message: `No remote function ${input.id}` } };
	const call = make_event(input);
	const finish = (/** @type {any} */ outcome) => ({ ...outcome, refreshes: call.refreshes, cookies: call.cookies, headers: call.headers });
	return storage.run(call, async () => {
		try {
			if (definition.kind === 'form') return finish(await run_form(definition, input.fields ?? {}));
			if (definition.kind === 'query_batch') {
				if (!Array.isArray(input.payload)) {
					return finish({ type: 'error', status: 400, error: { message: 'A batch query takes an array of arguments' } });
				}
				const args = input.payload;
				const values = [];
				for (const arg of args) values.push(await validated_arg(definition, arg));
				const pick = await definition.fn(values);
				const results = await Promise.all(values.map((v, i) => pick(v, i)));
				return finish({ type: 'result', result: encode(results) });
			}
			const value = await validated_arg(definition, 'payload' in input ? input.payload : undefined);
			return finish({ type: 'result', result: encode(await definition.fn(value)) });
		} catch (e) {
			return finish(failure(e));
		}
	});
}

/** @param {Definition} definition @param {Record<string, string | string[]>} fields */
async function run_form(definition, fields) {
	let data;
	try {
		data = convert_form(fields);
	} catch (e) {
		throw new HttpError(400, { message: e instanceof Error ? e.message : String(e) });
	}
	const input = data;
	if (definition.schema) {
		const out = await validate(definition.schema, data);
		if (out.issues) return { type: 'result', result: { type: 'invalid', status: 400, issues: out.issues }, input };
		data = out.value;
	}
	try {
		const result = await definition.fn(data, issue_builder());
		if (result instanceof ActionFailure) {
			return { type: 'result', result: { type: 'failure', status: result.status, data: encode(result.data) }, input };
		}
		return { type: 'result', result: { type: 'success', status: 200, data: encode(result) }, input };
	} catch (e) {
		if (e instanceof ValidationError) {
			return { type: 'result', result: { type: 'invalid', status: 400, issues: normalize_issues(e.issues) }, input };
		}
		throw e;
	}
}
