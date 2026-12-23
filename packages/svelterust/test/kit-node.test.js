import { describe, expect, test } from 'vitest';
import { node_builtins } from '../src/kit/node-builtins.js';
import { inspect, isDeepStrictEqual, promisify, types } from '../src/kit/node/util.js';
import { createRequire, isBuiltin } from '../src/kit/node/module.js';

/** @param {string} id @param {string} [importer] */
function resolve(id, importer) {
	const plugin = /** @type {any} */ (node_builtins());
	return plugin.resolveId(id, importer);
}

/** @param {string} id */
async function load(id) {
	const plugin = /** @type {any} */ (node_builtins());
	return /** @type {string} */ (await plugin.load(id));
}

describe('node built-ins in the server bundle', () => {
	test('bare and prefixed built-ins resolve to the generated module, packages do not', () => {
		expect(resolve('node:os')).toBe('\0svelterust:node:os');
		expect(resolve('os')).toBe('\0svelterust:node:os');
		expect(resolve('fs/promises')).toBe('\0svelterust:node:fs/promises');
		expect(resolve('devalue')).toBeNull();
	});

	test('the generated module and the stand-ins reach the engine module directly', () => {
		expect(resolve('node:os', '\0svelterust:node:os')).toEqual({ id: 'node:os', external: true });
		const process_stand_in = new URL('../src/kit/node/process.js', import.meta.url).pathname;
		expect(resolve('node:process', process_stand_in)).toEqual({
			id: 'node:process',
			external: true
		});
	});

	test("every name of Node's module is exported, preferring the stand-in, then the engine", async () => {
		const code = await load('\0svelterust:node:os');
		expect(code).toContain('import * as engine_ns from "node:os";');
		expect(code).toMatch(/import \* as stand_in_ns from ".*node\/os\.js";/);
		expect(code).toContain(
			'export const hostname = stand_in.hostname ?? engine.hostname ?? unavailable("os.hostname");'
		);
		expect(code).toContain('export const EOL = stand_in.EOL ?? engine.EOL ?? "\\n";');
	});

	test('a module the engine lacks is built from its stand-in alone', async () => {
		const code = await load('\0svelterust:node:http');
		expect(code).not.toContain('from "node:http"');
		expect(code).toContain('export const request = stand_in.request ?? engine.request');
	});
});

describe('the util stand-in', () => {
	test('inspect formats nested values like Node, with its depth limit, and marks cycles', () => {
		/** @type {any} */
		const value = { a: [1, 'two', { deep: { deeper: { deepest: 1 } } }], m: new Map([['k', 1]]) };
		value.self = value;
		expect(inspect(value)).toBe(
			"{ a: [ 1, 'two', { deep: [Object] } ], m: Map(1) { 'k' => 1 }, self: [Circular] }"
		);
		expect(inspect('top-level string')).toBe('top-level string');
	});

	test('promisify turns a callback API into a promise and honors the custom symbol', async () => {
		const add = (/** @type {number} */ a, /** @type {number} */ b, /** @type {Function} */ cb) =>
			cb(null, a + b);
		expect(await promisify(add)(2, 3)).toBe(5);
		const fails = (/** @type {Function} */ cb) => cb(new Error('nope'));
		await expect(promisify(fails)()).rejects.toThrow('nope');
		const custom = () => {};
		/** @type {any} */ (custom)[promisify.custom] = async () => 'custom';
		expect(await promisify(custom)()).toBe('custom');
	});

	test('isDeepStrictEqual compares structure, prototypes and collections', () => {
		expect(isDeepStrictEqual({ a: [1, { b: 2 }] }, { a: [1, { b: 2 }] })).toBe(true);
		expect(isDeepStrictEqual({ a: 1 }, { a: '1' })).toBe(false);
		expect(isDeepStrictEqual(new Map([[1, 2]]), new Map([[1, 2]]))).toBe(true);
		expect(isDeepStrictEqual([], {})).toBe(false);
	});

	test('types recognizes built-in kinds', () => {
		expect(types.isPromise(Promise.resolve())).toBe(true);
		expect(types.isUint8Array(new Uint8Array())).toBe(true);
		expect(types.isAsyncFunction(async () => {})).toBe(true);
		expect(types.isDate({})).toBe(false);
	});
});

describe('the module stand-in', () => {
	test('isBuiltin knows the built-ins and require explains that it is unavailable', () => {
		expect(isBuiltin('node:fs')).toBe(true);
		expect(isBuiltin('left-pad')).toBe(false);
		expect(() => createRequire()('left-pad')).toThrow(/not available in the svelterust engine/);
	});
});
