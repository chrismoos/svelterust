import * as llrt from 'node:util';

const DEFAULT_DEPTH = 2;
const custom_inspect = Symbol.for('nodejs.util.inspect.custom');
const custom_promisify = Symbol.for('nodejs.util.promisify.custom');

/**
 * @param {unknown} value
 * @param {{ depth?: number | null }} [options]
 * @returns {string}
 */
export function inspect(value, options = {}) {
	const depth = options.depth === null ? Infinity : (options.depth ?? DEFAULT_DEPTH);
	return format_value(value, depth, new Set());
}
inspect.custom = custom_inspect;

/**
 * @param {any} value
 * @param {number} depth
 * @param {Set<unknown>} seen
 * @returns {string}
 */
function format_value(value, depth, seen) {
	if (value === null) return 'null';
	switch (typeof value) {
		case 'string':
			return seen.size === 0 ? value : `'${value.replace(/'/g, "\\'")}'`;
		case 'bigint':
			return `${value}n`;
		case 'symbol':
			return value.toString();
		case 'function':
			return `[Function: ${value.name || '(anonymous)'}]`;
		case 'object':
			break;
		default:
			return String(value);
	}
	if (typeof value[custom_inspect] === 'function') {
		return String(value[custom_inspect](depth, { depth }, inspect));
	}
	if (seen.has(value)) return '[Circular]';
	if (value instanceof Error) return value.stack ?? `${value.name}: ${value.message}`;
	if (value instanceof Date) return value.toISOString();
	if (value instanceof RegExp) return value.toString();
	if (depth < 0) return Array.isArray(value) ? '[Array]' : '[Object]';

	seen.add(value);
	try {
		const inner = (/** @type {any} */ v) => format_value(v, depth - 1, seen);
		if (Array.isArray(value)) return `[ ${value.map(inner).join(', ')} ]`;
		if (value instanceof Map) {
			return `Map(${value.size}) { ${[...value].map(([k, v]) => `${inner(k)} => ${inner(v)}`).join(', ')} }`;
		}
		if (value instanceof Set) return `Set(${value.size}) { ${[...value].map(inner).join(', ')} }`;
		if (ArrayBuffer.isView(value)) {
			return `${value.constructor.name}(${/** @type {any} */ (value).length}) [ ${Array.from(/** @type {any} */ (value)).join(', ')} ]`;
		}
		const entries = Object.keys(value).map((k) => `${/^[A-Za-z_$][\w$]*$/.test(k) ? k : `'${k}'`}: ${inner(value[k])}`);
		const name = value.constructor && value.constructor !== Object ? `${value.constructor.name} ` : '';
		return entries.length ? `${name}{ ${entries.join(', ')} }` : `${name}{}`;
	} finally {
		seen.delete(value);
	}
}

/**
 * @param {Function} fn
 * @returns {(...args: any[]) => Promise<any>}
 */
export function promisify(fn) {
	if (typeof (/** @type {any} */ (fn)[custom_promisify]) === 'function') {
		return /** @type {any} */ (fn)[custom_promisify];
	}
	return function (/** @type {any[]} */ ...args) {
		return new Promise((resolve, reject) => {
			// @ts-expect-error `this` is whatever the caller passes
			fn.call(this, ...args, (/** @type {any} */ error, /** @type {any} */ result) =>
				error ? reject(error) : resolve(result)
			);
		});
	};
}
promisify.custom = custom_promisify;

/** @param {(...args: any[]) => Promise<any>} fn */
export function callbackify(fn) {
	return function (/** @type {any[]} */ ...args) {
		const callback = args.pop();
		// @ts-expect-error `this` is whatever the caller passes
		fn.apply(this, args).then(
			(/** @type {any} */ result) => callback(null, result),
			(/** @type {any} */ error) => callback(error ?? new Error('Promise was rejected with a falsy value'))
		);
	};
}

/** @type {Set<string>} */
const warned = new Set();

/**
 * @template {Function} T
 * @param {T} fn
 * @param {string} message
 * @param {string} [code]
 * @returns {T}
 */
export function deprecate(fn, message, code) {
	return /** @type {any} */ (
		function (/** @type {any[]} */ ...args) {
			const key = code ?? message;
			if (!warned.has(key)) {
				warned.add(key);
				console.warn(`DeprecationWarning: ${message}`);
			}
			// @ts-expect-error `this` is whatever the caller passes
			return fn.apply(this, args);
		}
	);
}

export function debuglog() {
	const log = () => {};
	log.enabled = false;
	return log;
}

/**
 * @param {unknown} a
 * @param {unknown} b
 * @returns {boolean}
 */
export function isDeepStrictEqual(a, b) {
	if (Object.is(a, b)) return true;
	if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
	if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(b)) return false;
	if (a instanceof Date) return a.getTime() === /** @type {Date} */ (b).getTime();
	if (a instanceof Map || a instanceof Set) {
		const other = /** @type {Map<any, any>} */ (b);
		if (a.size !== other.size) return false;
		for (const [k, v] of /** @type {Map<any, any>} */ (a)) {
			if (!other.has(k) || !isDeepStrictEqual(v, other.get(k))) return false;
		}
		return true;
	}
	const keys_a = Reflect.ownKeys(a);
	const keys_b = Reflect.ownKeys(b);
	if (keys_a.length !== keys_b.length) return false;
	return keys_a.every((k) => isDeepStrictEqual(/** @type {any} */ (a)[k], /** @type {any} */ (b)[k]));
}

/** @param {string} text */
export function stripVTControlCharacters(text) {
	return text.replace(/\u001b\[[0-9;]*[A-Za-z]/g, '');
}

const AsyncFunction = (async () => {}).constructor;
const GeneratorFunction = function* () {}.constructor;

export const types = {
	isPromise: (/** @type {any} */ v) => v instanceof Promise,
	isDate: (/** @type {any} */ v) => v instanceof Date,
	isRegExp: (/** @type {any} */ v) => v instanceof RegExp,
	isMap: (/** @type {any} */ v) => v instanceof Map,
	isSet: (/** @type {any} */ v) => v instanceof Set,
	isWeakMap: (/** @type {any} */ v) => v instanceof WeakMap,
	isWeakSet: (/** @type {any} */ v) => v instanceof WeakSet,
	isNativeError: (/** @type {any} */ v) => v instanceof Error,
	isArrayBuffer: (/** @type {any} */ v) => v instanceof ArrayBuffer,
	isAnyArrayBuffer: (/** @type {any} */ v) => v instanceof ArrayBuffer,
	isTypedArray: (/** @type {any} */ v) => ArrayBuffer.isView(v) && !(v instanceof DataView),
	isUint8Array: (/** @type {any} */ v) => v instanceof Uint8Array,
	isDataView: (/** @type {any} */ v) => v instanceof DataView,
	isAsyncFunction: (/** @type {any} */ v) => v instanceof AsyncFunction,
	isGeneratorFunction: (/** @type {any} */ v) => v instanceof GeneratorFunction,
	isProxy: () => false
};

export const format = llrt.format;
export const inherits = llrt.inherits;
export const TextEncoder = llrt.TextEncoder;
export const TextDecoder = llrt.TextDecoder;

/** @param {object} _options @param {any[]} args */
export function formatWithOptions(_options, ...args) {
	return llrt.format(...args);
}

export const isArray = Array.isArray;

export default {
	inspect,
	promisify,
	callbackify,
	deprecate,
	debuglog,
	isDeepStrictEqual,
	stripVTControlCharacters,
	types,
	format,
	formatWithOptions,
	inherits,
	TextEncoder,
	TextDecoder,
	isArray
};
