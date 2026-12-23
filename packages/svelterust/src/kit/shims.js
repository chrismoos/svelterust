// LLRT's `node:process` exports the keys that `process` has when it first loads, so it must load
// before the members below are added.
import 'node:process';
import { EventEmitter } from 'node:events';
import { install } from './web.js';

install();

/** @type {any} */
const g = globalThis;

g.global ??= globalThis;

// SvelteKit passes URL-like objects, such as its tracked `event.url`, as the base of `new URL`,
// and LLRT's URL rejects them.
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

// Server code and error reporters read the message from the first line of the stack, as V8 formats
// it.
/** @type {any} */ (Error).prepareStackTrace = (/** @type {any} */ error, /** @type {any[]} */ frames) => {
	let head;
	try {
		head = Error.prototype.toString.call(error);
	} catch {
		head = 'Error';
	}
	const lines = frames.map((frame) => {
		const fn = frame.getFunctionName?.() ?? null;
		const location = `${frame.getFileName?.() ?? '<anonymous>'}:${frame.getLineNumber?.() ?? 0}:${frame.getColumnNumber?.() ?? 0}`;
		return fn ? `    at ${fn} (${location})` : `    at ${location}`;
	});
	return [head, ...lines].join('\n');
};

const emitter = new EventEmitter();
/** @type {any} */
const proc = g.process;
for (const method of ['on', 'once', 'off', 'addListener', 'removeListener', 'removeAllListeners', 'emit', 'listeners', 'listenerCount']) {
	const fn = /** @type {any} */ (emitter)[method];
	if (typeof fn === 'function') proc[method] ??= fn.bind(emitter);
}
proc.nextTick ??= (/** @type {Function} */ fn, /** @type {any[]} */ ...args) => queueMicrotask(() => fn(...args));
proc.emitWarning ??= (/** @type {any} */ warning) => console.warn(String(warning?.message ?? warning));
proc.memoryUsage ??= () => ({ rss: 0, heapTotal: 0, heapUsed: 0, external: 0, arrayBuffers: 0 });
proc.cpuUsage ??= () => ({ user: 0, system: 0 });
proc.uptime ??= () => performance.now() / 1000;
proc.features ??= {};
proc.stdout ??= { fd: 1, isTTY: false, write: (/** @type {any} */ chunk) => (console.log(String(chunk).replace(/\n$/, '')), true) };
proc.stderr ??= { fd: 2, isTTY: false, write: (/** @type {any} */ chunk) => (console.error(String(chunk).replace(/\n$/, '')), true) };

