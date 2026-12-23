import { builtinModules } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));

const ENGINE_MODULES = new Set([
	'assert', 'async_hooks', 'buffer', 'child_process', 'crypto', 'dgram', 'dns', 'events', 'fs', 'fs/promises',
	'https', 'net', 'os', 'path', 'perf_hooks', 'process', 'stream/web', 'string_decoder', 'timers',
	'tty', 'url', 'util', 'zlib'
]);

/**
 * Their exports replace the engine's.
 *
 * @type {Record<string, string>}
 */
const STAND_INS = {
	async_hooks: path.join(here, 'async-hooks.js'),
	fs: path.join(here, 'node/fs.js'),
	http: path.join(here, 'node/http.js'),
	module: path.join(here, 'node/module.js'),
	os: path.join(here, 'node/os.js'),
	process: path.join(here, 'node/process.js'),
	stream: path.join(here, 'node/stream.js'),
	util: path.join(here, 'node/util.js'),
	worker_threads: path.join(here, 'node/worker_threads.js')
};

const PREFIX = '\0svelterust:node:';

const RESERVED = new Set(['default', 'delete', 'function', 'class', 'new', 'import', 'export']);

/**
 * Every `node:*` import links. A name that neither a stand-in nor the engine provides becomes a
 * function that throws when it is called.
 *
 * @returns {import('rolldown').Plugin}
 */
export function node_builtins() {
	const own = new Set(Object.values(STAND_INS));
	return {
		name: 'svelterust-node-builtins',
		resolveId(id, importer) {
			const name = id.startsWith('node:') ? id.slice('node:'.length) : builtinModules.includes(id) ? id : null;
			if (name === null) return null;
			if (importer && (importer.startsWith(PREFIX) || own.has(importer)) && ENGINE_MODULES.has(name)) {
				return { id: `node:${name}`, external: true };
			}
			return PREFIX + name;
		},
		async load(id) {
			if (!id.startsWith(PREFIX)) return null;
			const name = id.slice(PREFIX.length);
			/** @type {Record<string, unknown>} */
			const node = await import(`node:${name}`).catch(() => ({}));
			const names = Object.keys(node).filter((k) => /^[A-Za-z_$][\w$]*$/.test(k) && !RESERVED.has(k));
			const lines = [];
			if (ENGINE_MODULES.has(name)) lines.push(`import * as engine_ns from ${JSON.stringify(`node:${name}`)};`);
			else lines.push('const engine_ns = {};');
			if (STAND_INS[name]) lines.push(`import * as stand_in_ns from ${JSON.stringify(STAND_INS[name])};`);
			else lines.push('const stand_in_ns = {};');
			lines.push(
				'const merged = (ns) => (ns.default && typeof ns.default === "object" ? { ...ns.default, ...ns } : ns);',
				'const engine = merged(engine_ns);',
				'const stand_in = merged(stand_in_ns);',
				`const unavailable = (what) => function () { throw new Error(\`\${what} is not available in the svelterust engine. Call a Rust function instead.\`); };`
			);
			for (const k of names) {
				const value = node[k];
				const fallback =
					typeof value === 'function'
						? `unavailable(${JSON.stringify(`${name}.${k}`)})`
						: value === null || ['string', 'number', 'boolean'].includes(typeof value)
							? JSON.stringify(value)
							: 'undefined';
				lines.push(`export const ${k} = stand_in.${k} ?? engine.${k} ?? ${fallback};`);
			}
			lines.push(`export default { ...engine, ...stand_in, ${names.join(', ')} };`);
			return lines.join('\n');
		}
	};
}
