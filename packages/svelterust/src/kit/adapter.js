import fs from 'node:fs';
import process from 'node:process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { rolldown } from 'rolldown';
import { node_builtins } from './node-builtins.js';

const here = path.dirname(fileURLToPath(import.meta.url));
/**
 * SvelteKit's server modules keep their own files, because they need distinct `import.meta.url`
 * values. The rest shares one chunk, so that cyclic dependencies initialize in order.
 *
 * @param {string} id
 * @param {string} server_dir
 */
function chunk_name(id, server_dir) {
	const file = id.replace(/\\/g, '/');
	if (!file.includes('/node_modules/') && file.startsWith(server_dir + '/')) {
		return file.slice(server_dir.length + 1).replace(/\.js$/, '');
	}
	return '_svelterust/dependencies';
}

/**
 * Forwards calls to a binary started with `cargo run -- functions`.
 *
 * @param {string | undefined} url
 */
function dev_bridge(url) {
	return {
		/** @param {string} name @param {any} [args] */
		async call(name, args) {
			if (!url) {
				throw new Error(
					`event.platform.rust.call('${name}') needs the Rust functions: run \`cargo run -- functions\` and set SVELTERUST_FUNCTIONS to its URL`
				);
			}
			const response = await fetch(`${url.replace(/\/$/, '')}/__svelterust/call/${encodeURIComponent(name)}`, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify(args ?? null)
			});
			const result = await response.json();
			if (result.error) throw new Error(result.error);
			return result.value;
		}
	};
}

/**
 * Builds a SvelteKit app that a Rust binary embeds.
 *
 * @param {{ out?: string }} [options]
 */
export default function adapter({ out = 'build' } = {}) {
	return {
		name: 'svelterust',
		/** @param {any} builder */
		async adapt(builder) {
			fs.rmSync(out, { recursive: true, force: true });
			const base = builder.config.paths.base;

			builder.log.minor('Copying assets');
			builder.writeClient(`${out}/client${base}`);
			builder.writePrerendered(`${out}/prerendered${base}`);

			builder.log.minor('Bundling the server for the svelterust engines');
			const server = builder.getServerDirectory();
			const instance = `${server}/svelterust-instance.js`;
			builder.generateServerInstance(instance);
			// Instrumentation reads the process environment, so it is set before any module runs.
			const instrumentation = builder.hasServerInstrumentationFile()
				? [
						builder.createInstrumentationInitializer({
							outputDirectory: server,
							environment: 'export default globalThis.__svelterust_env;'
						}),
						`${server}/instrumentation.server.js`
					]
				: [];
			const bundle = await rolldown({
				input: { 'svelterust-entry': path.join(here, 'entry.js') },
				platform: 'neutral',
				tsconfig: false,
				resolve: { conditionNames: ['import', 'module', 'default'], mainFields: ['module', 'main'] },
				plugins: [
					{
						name: 'svelterust-kit-instance',
						load: (id) =>
							id === '\0svelterust:instrumentation'
								? instrumentation.map((file) => `import ${JSON.stringify(path.resolve(file))};`).join('\n')
								: null,
						resolveId(id) {
							if (id === 'svelterust:kit-instance') return path.resolve(instance);
							if (id === 'svelterust:instrumentation') return '\0svelterust:instrumentation';
							return null;
						}
					},
					node_builtins()
				],
				logLevel: 'warn',
				onLog(level, log, handler) {
					if (log.code === 'UNRESOLVED_IMPORT') {
						throw new Error(`The server bundle cannot include a dependency: ${log.message}`);
					}
					handler(level, log);
				}
			});
			const server_dir = path.resolve(server).replace(/\\/g, '/');
			await bundle.write({
				dir: `${out}/server`,
				format: 'esm',
				strictExecutionOrder: true,
				entryFileNames: '[name].js',
				chunkFileNames: '[name].js',
				codeSplitting: { groups: [{ name: (id) => chunk_name(id, server_dir) }] }
			});
			await bundle.close();

			const prerendered = builder.prerendered;
			fs.writeFileSync(
				`${out}/kit.json`,
				JSON.stringify(
					{
						entry: 'server/svelterust-entry.js',
						base,
						app_path: builder.getAppPath(),
						pages: Object.fromEntries([...prerendered.pages].map(([p, { file }]) => [p, file])),
						assets: Object.fromEntries([...prerendered.assets].map(([p, { type }]) => [p, type])),
						redirects: Object.fromEntries(prerendered.redirects),
						mime_types: builder.mimeTypes ?? {}
					},
					null,
					'\t'
				)
			);
		},
		emulate() {
			return {
				platform: () => ({ rust: dev_bridge(process.env.SVELTERUST_FUNCTIONS) })
			};
		},
		supports: {
			read: () => true,
			instrumentation: () => true
		}
	};
}
