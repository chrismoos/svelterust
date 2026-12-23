// The engine gives every promise reaction the context it was registered in, so stores survive
// `await`.
import * as llrt from 'node:async_hooks';

/** @typedef {Map<AsyncLocalStorage<any>, any> | undefined} Frame */

/** @type {any} */
const g = globalThis;

/** @type {() => Frame} */
const get_frame = g.__svelterust_get_async_context;

/** @type {(frame: Frame) => void} */
const set_frame = g.__svelterust_set_async_context;

/**
 * @template T
 * @param {Frame} frame
 * @param {() => T} fn
 */
function run_in(frame, fn) {
	const previous = get_frame();
	set_frame(frame);
	try {
		return fn();
	} finally {
		set_frame(previous);
	}
}

/** @param {Function} fn */
function bind_to_current(fn) {
	const frame = get_frame();
	return function (/** @type {any[]} */ ...args) {
		// @ts-expect-error `this` is whatever the caller passes
		return run_in(frame, () => fn.apply(this, args));
	};
}

for (const name of ['setTimeout', 'setInterval', 'setImmediate', 'queueMicrotask']) {
	const original = g[name];
	if (typeof original !== 'function') continue;
	g[name] = (/** @type {any} */ callback, /** @type {any[]} */ ...rest) =>
		original(typeof callback === 'function' ? bind_to_current(callback) : callback, ...rest);
}

/** @template T */
export class AsyncLocalStorage {
	#enabled = true;

	/** @returns {T | undefined} */
	getStore() {
		return this.#enabled ? get_frame()?.get(this) : undefined;
	}

	/**
	 * @template R
	 * @param {T} store
	 * @param {(...args: any[]) => R} fn
	 * @param {...any} args
	 * @returns {R}
	 */
	run(store, fn, ...args) {
		this.#enabled = true;
		const frame = new Map(get_frame());
		frame.set(this, store);
		return run_in(frame, () => fn(...args));
	}

	/**
	 * @template R
	 * @param {(...args: any[]) => R} fn
	 * @param {...any} args
	 * @returns {R}
	 */
	exit(fn, ...args) {
		const frame = new Map(get_frame());
		frame.delete(this);
		return run_in(frame, () => fn(...args));
	}

	/** @param {T} store */
	enterWith(store) {
		this.#enabled = true;
		const frame = new Map(get_frame());
		frame.set(this, store);
		set_frame(frame);
	}

	disable() {
		this.#enabled = false;
		const current = get_frame();
		if (current?.has(this)) {
			const frame = new Map(current);
			frame.delete(this);
			set_frame(frame);
		}
	}

	/**
	 * @template {Function} F
	 * @param {F} fn
	 * @returns {F}
	 */
	static bind(fn) {
		return /** @type {any} */ (bind_to_current(fn));
	}

	static snapshot() {
		const frame = get_frame();
		return (/** @type {Function} */ fn, /** @type {any[]} */ ...args) => run_in(frame, () => fn(...args));
	}
}

export const createHook = llrt.createHook;
export const executionAsyncId = llrt.executionAsyncId;
export const triggerAsyncId = llrt.triggerAsyncId;

export default { AsyncLocalStorage, createHook, executionAsyncId, triggerAsyncId };
