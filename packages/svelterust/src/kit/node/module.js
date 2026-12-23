// The engine has no CommonJS loader.
import { unavailable } from './unavailable.js';

export const builtinModules = [
	'assert', 'async_hooks', 'buffer', 'child_process', 'crypto', 'dgram', 'dns', 'events', 'fs',
	'fs/promises', 'http', 'https', 'module', 'net', 'os', 'path', 'perf_hooks', 'process',
	'stream', 'stream/web', 'string_decoder', 'timers', 'tty', 'url', 'util', 'worker_threads', 'zlib'
];

/** @param {string} name */
export function isBuiltin(name) {
	return builtinModules.includes(name.replace(/^node:/, ''));
}

export function createRequire() {
	const require = (/** @type {string} */ id) => {
		throw unavailable(`require('${id}')`);
	};
	require.resolve = (/** @type {string} */ id) => {
		throw unavailable(`require.resolve('${id}')`);
	};
	require.cache = {};
	return require;
}

export function register() {}

export class Module {}

export default { builtinModules, isBuiltin, createRequire, register, Module };
