import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { loadEnv } from 'vite';
import { copy_dir } from './copy.js';
import { find_env_file, load_env_config, public_env_module, resolve_static_public_env } from './env.js';
import { static_page_options } from './options.js';
import { scan_matchers, scan_routes } from './routes.js';
import { write_project_files } from './sync.js';

const runtime = fileURLToPath(new URL('../runtime', import.meta.url));
const posix = (/** @type {string} */ p) => p.split(path.sep).join('/');

const CLIENT_MANIFEST = 'virtual:svelterust/client-manifest';
const CLIENT_ENTRY = 'virtual:svelterust/client-entry';
const SERVER_ENTRY = 'virtual:svelterust/server-entry';
const APP_ENV_PUBLIC = '$app/env/public';
const APP_MANIFEST = '$app/manifest';
const SERVICE_WORKER_STUB = 'virtual:svelterust/no-service-worker';

const APP_MODULES = {
	'$app/state': { client: 'app/state.svelte.js', server: 'app/state.svelte.js' },
	'$app/navigation': { client: 'app/navigation.client.js', server: 'app/navigation.server.js' },
	'$app/forms': { client: 'app/forms.client.js', server: 'app/forms.server.js' },
	'$app/env': { client: 'app/env.js', server: 'app/env.js' },
	'$app/paths': { client: 'app/paths.js', server: 'app/paths.js' },
	'$app/service-worker': { client: 'app/service-worker.js', server: 'app/service-worker.js' },
	'@sveltejs/kit': { client: 'kit.js', server: 'kit.js' },
	'@sveltejs/kit/env': { client: 'env.js', server: 'env.js' }
};

/**
 * @typedef {{
 *   routes?: string,
 *   params?: string,
 *   lib?: string,
 *   static?: string,
 *   out?: string,
 *   appTemplate?: string,
 *   errorTemplate?: string,
 *   hooks?: { client?: string, universal?: string },
 *   serviceWorker?: string,
 *   registerServiceWorker?: boolean,
 *   paths?: { base?: string, assets?: string, relative?: boolean },
 *   version?: { name?: string, pollInterval?: number },
 *   publicPrefix?: string,
 *   svelte?: Record<string, any>,
 *   adapter?: { name: string, pages?: string, fallback?: string | null },
 * }} Options
 */

/**
 * The SvelteRust Vite plugin.
 *
 * @param {Options} [options]
 * @returns {import('vite').Plugin[]}
 */
export function svelterust(options = {}) {
	if (options.publicPrefix === '') {
		throw new Error('svelterust: publicPrefix must not be empty, since it would make every environment variable public');
	}
	/** @type {string} */
	let cwd;
	/** @type {ReturnType<typeof resolve_options>} */
	let opts;
	/** @type {string} */
	let mode;
	/** @type {string} */
	let version;
	/** @type {import('./env.js').EnvConfig} */
	let env_config = { file: null, variables: {}, public_static: [], public_dynamic: [], all_public: [] };
	/** `svelterust dev` builds only the server bundle. */
	const ssr_only = process.env.SVELTERUST_SSR_ONLY === '1';

	const scan = () => {
		const { nodes, routes } = scan_routes(opts.routes, cwd);
		const matchers = scan_matchers(opts.params, cwd);
		for (const route of routes) {
			for (const p of route.params) {
				if (p.matcher && !matchers[p.matcher]) {
					throw new Error(`${route.id}: no parameter matcher at ${posix(path.relative(cwd, opts.params))}/${p.matcher}.ts`);
				}
			}
		}
		return { nodes, routes, matchers };
	};

	const abs = (/** @type {string} */ rel) => posix(path.resolve(cwd, rel));
	const service_worker_file = () =>
		['.ts', '.js'].map((ext) => opts.serviceWorker + ext).find((f) => fs.existsSync(f)) ?? null;
	const hook_file = (/** @type {string} */ base) =>
		['.ts', '.js'].map((ext) => path.resolve(cwd, base + ext)).find((f) => fs.existsSync(f)) ?? null;

	/** @type {import('vite').Plugin} */
	const core = {
		name: 'svelterust',

		async config(config, env) {
			cwd = posix(config.root ? path.resolve(config.root) : process.cwd());
			mode = env.mode;
			opts = resolve_options(options, cwd);
			version = opts.version.name ?? String(Date.now());
			env_config = await load_env_config(cwd);
			write_project_files(cwd, opts, env_config);
			const out = opts.out;
			const dev_server = process.env.SVELTERUST_VITE;
			return {
				appType: 'custom',
				// Pages from the Rust server load modules from the dev server.
				server: dev_server ? { origin: dev_server, cors: true } : undefined,
				base: (opts.paths.assets || opts.paths.base) + '/',
				experimental: {
					// Imported asset URLs must follow the page and not the build's absolute base.
					renderBuiltUrl: opts.paths.relative
						? (/** @type {string} */ filename, /** @type {{ ssr: boolean }} */ { ssr }) =>
								ssr ? { runtime: `globalThis.__svelterust_asset_url(${JSON.stringify(filename)})` } : { relative: true }
						: undefined
				},
				publicDir: false,
				define: {
					__SVELTERUST_VERSION__: JSON.stringify(version),
					__SVELTERUST_BASE__: JSON.stringify(opts.paths.base),
					__SVELTERUST_ASSETS__: JSON.stringify(opts.paths.assets)
				},
				builder: {
					async buildApp(builder) {
						fs.rmSync(out, { recursive: true, force: true });
						await builder.build(builder.environments.ssr);
						if (ssr_only) return;
						await builder.build(builder.environments.client);
						if (service_worker_file()) await builder.build(builder.environments.service_worker);
					}
				},
				environments: {
					client: {
						build: {
							outDir: path.join(out, 'client'),
							emptyOutDir: false,
							manifest: '.vite/manifest.json',
							assetsDir: '_app/immutable/assets',
							copyPublicDir: false,
							modulePreload: { polyfill: false },
							rolldownOptions: {
								input: { start: CLIENT_ENTRY },
								output: {
									entryFileNames: '_app/immutable/entry/[name].[hash].js',
									chunkFileNames: '_app/immutable/chunks/[name].[hash].js',
									assetFileNames: '_app/immutable/assets/[name].[hash][extname]'
								},
								preserveEntrySignatures: 'strict'
							}
						}
					},
					service_worker: {
						consumer: 'client',
						build: {
							outDir: path.join(out, 'client'),
							emptyOutDir: false,
							copyPublicDir: false,
							modulePreload: false,
							rolldownOptions: {
								input: { 'service-worker': service_worker_file() ?? SERVICE_WORKER_STUB },
								output: {
									format: 'iife',
									entryFileNames: 'service-worker.js',
									codeSplitting: false
								}
							}
						}
					},
					ssr: {
						resolve: { noExternal: true, conditions: ['svelte', 'module', 'import', 'default'], externalConditions: [] },
						build: {
							outDir: path.join(out, 'server'),
							emptyOutDir: false,
							ssr: true,
							target: 'es2023',
							minify: false,
							// Without a client build, the server build's assets are the ones pages link to.
							emitAssets: ssr_only,
							// Asset URLs in server-rendered HTML must match the files the client build emits.
							assetsDir: '_app/immutable/assets',
							rolldownOptions: {
								input: { ssr: SERVER_ENTRY },
								external: [/^node:/],
								output: {
									format: 'es',
									entryFileNames: 'ssr.js',
									assetFileNames: '_app/immutable/assets/[name].[hash][extname]',
									codeSplitting: false
								}
							}
						}
					}
				}
			};
		},

		resolveId: {
			// Runs before Vite's resolution, so that `@sveltejs/kit` resolves to this runtime even
			// when it is installed.
			order: 'pre',
			handler(id, importer) {
				const consumer = this.environment?.config?.consumer === 'server' ? 'server' : 'client';
				const remote = resolve_remote(id, importer);
				if (remote && !(remote.endsWith('.ts') || remote.endsWith('.js'))) return `\0${REMOTE_PREFIX}${consumer}:${remote}`;
				// Components and universal loads get stubs, because the functions run only on the
				// server.
				if (remote && !(consumer === 'server' && is_server_only(importer))) return `\0${REMOTE_PREFIX}${consumer}:${remote}`;
				if (id in APP_MODULES) {
					return path.join(runtime, /** @type {any} */ (APP_MODULES)[id][consumer]);
				}
				if (id === '$app/env/private' || id === '$env/static/private' || id === '$env/dynamic/private') {
					throw new Error(
						`${id} is not available: private environment variables live in Rust. Read them with svelterust::env::private or routes::env::static_private in a +page.server.rs or +server.rs`
					);
				}
				if (id === '$app/environment') {
					throw new Error("'$app/environment' has been replaced by '$app/env'");
				}
				if (id === '$app/stores') {
					throw new Error("'$app/stores' has been removed. Import `page`, `navigating` and `updated` from '$app/state' instead");
				}
				if (id === '$env/static/public' || id === '$env/dynamic/public') {
					throw new Error(`'${id}' has been replaced by '$app/env/public' with explicit declarations in src/env.ts`);
				}
				if (id === '$service-worker') {
					throw new Error("'$service-worker' has been replaced by '$app/service-worker', '$app/manifest' and '$app/env'");
				}
				if (id === '$lib' || id.startsWith('$lib/')) {
					throw new Error("'$lib' has been removed. Configure '#lib' in package.json \"imports\" and import from '#lib/...' instead");
				}
				if (id === '$app/server') {
					if (consumer === 'server') return path.join(runtime, 'app/server.js');
					throw new Error(`$app/server is only available in server code, such as *.remote.ts files, not in ${importer}`);
				}
				if (id === SERVICE_WORKER_STUB) return '\0' + id;
				if (
					id === CLIENT_MANIFEST ||
					id === CLIENT_ENTRY ||
					id === SERVER_ENTRY ||
					id === APP_ENV_PUBLIC ||
					id === APP_MANIFEST
				) {
					return '\0' + id;
				}
			}
		},

		load(id) {
			if (id === '\0' + APP_ENV_PUBLIC) {
				if (env_config.file) this.addWatchFile(env_config.file);
				return public_env_module(env_config, loadEnv(mode, cwd, ''));
			}
			if (id === '\0' + CLIENT_ENTRY) {
				return `export { start } from ${JSON.stringify(posix(path.join(runtime, 'client/client.js')))};`;
			}
			if (id === '\0' + CLIENT_MANIFEST) return client_manifest();
			if (id === '\0' + SERVER_ENTRY) return server_entry();
			if (id === '\0' + APP_MANIFEST) return app_manifest_module();
			if (id === '\0' + SERVICE_WORKER_STUB) return '';
			if (id.startsWith('\0' + REMOTE_PREFIX)) {
				const [consumer, ...file_parts] = id.slice(1 + REMOTE_PREFIX.length).split(':');
				const file = file_parts.join(':');
				this.addWatchFile(file);
				return remote_module(file, /** @type {'client' | 'server'} */ (consumer));
			}
		},

		async configurePreviewServer(server) {
			const port = Number(process.env.SVELTERUST_PREVIEW_PORT ?? 4180);
			const child = spawn('cargo', ['run', '--release', '-q'], {
				cwd,
				stdio: 'inherit',
				env: { ...process.env, PORT: String(port), HOST: '127.0.0.1' }
			});
			const stop = () => child.exitCode === null && child.kill('SIGTERM');
			server.httpServer?.on('close', stop);
			process.on('exit', stop);
			for (let i = 0; i < 600; i++) {
				if (child.exitCode !== null || child.signalCode !== null) {
					throw new Error(`svelterust preview server exited with code ${child.exitCode ?? child.signalCode}`);
				}
				const up = await new Promise((resolve) => {
					const req = http.get({ host: '127.0.0.1', port, path: '/' }, (res) => {
						res.resume();
						resolve(true);
					});
					req.on('error', () => resolve(false));
				});
				if (up) break;
				await new Promise((r) => setTimeout(r, 500));
			}
			server.middlewares.use((req, res) => {
				const upstream = http.request(
					{ host: '127.0.0.1', port, path: req.url, method: req.method, headers: req.headers },
					(up) => {
						res.writeHead(up.statusCode ?? 502, up.headers);
						up.pipe(res);
					}
				);
				upstream.on('error', () => {
					res.statusCode = 502;
					res.end();
				});
				req.pipe(upstream);
			});
		},

		async watchChange(id) {
			const env_file = find_env_file(cwd);
			if (id.startsWith(opts.routes) || id.startsWith(opts.params) || (env_file && posix(id) === env_file)) {
				env_config = await load_env_config(cwd);
				write_project_files(cwd, opts, env_config);
			}
		},

		// Also runs after each rebuild in watch mode.
		writeBundle() {
			if (this.environment?.name === 'service_worker') return;
			const client_ready = ssr_only || fs.existsSync(path.join(opts.out, 'client/.vite/manifest.json'));
			if (client_ready && fs.existsSync(path.join(opts.out, 'server/ssr.js'))) {
				write_manifest();
			}
		}
	};

	function remote_schema_files() {
		const src = path.dirname(opts.lib);
		/** @type {{ id: string, file: string }[]} */
		const out = [];
		const walk = (/** @type {string} */ dir) => {
			if (!fs.existsSync(dir)) return;
			for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
				const full = path.join(dir, e.name);
				if (e.isDirectory()) {
					if (!e.name.startsWith('.') && e.name !== 'node_modules') walk(full);
				} else if (e.name.endsWith('.remote.rs')) {
					const stem = full.slice(0, -'.rs'.length);
					const schema = ['.schema.ts', '.schema.js'].map((ext) => stem + ext).find((f) => fs.existsSync(f));
					if (schema) out.push({ id: posix(path.relative(src, stem)).replace(/\.remote$/, ''), file: schema });
				}
			}
		};
		walk(src);
		return out.sort((a, b) => (a.id < b.id ? -1 : 1));
	}

	/**
	 * @param {string} id
	 * @param {string | undefined} importer
	 */
	function resolve_remote(id, importer) {
		const stem = id.replace(/\.(js|ts)$/, '');
		if (!stem.endsWith('.remote')) return null;
		let full;
		if (stem.startsWith('#lib/')) full = path.join(opts.lib, stem.slice(5));
		else if (stem.startsWith('.') && importer) full = path.resolve(path.dirname(importer.replace(/\?.*$/, '')), stem);
		else if (path.isAbsolute(stem)) full = stem;
		else return null;
		const found = REMOTE_EXTENSIONS.map((ext) => full + ext).filter((f) => fs.existsSync(f));
		if (found.length > 1) throw new Error(`${posix(full)} has remote functions in both ${found.map((f) => path.basename(f)).join(' and ')}: keep one`);
		return found.length ? posix(found[0]) : null;
	}

	function js_remote_files() {
		const src = path.dirname(opts.lib);
		/** @type {{ prefix: string, file: string }[]} */
		const out = [];
		const walk = (/** @type {string} */ dir) => {
			if (!fs.existsSync(dir)) return;
			for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
				const full = path.join(dir, e.name);
				if (e.isDirectory()) {
					if (!e.name.startsWith('.') && e.name !== 'node_modules') walk(full);
				} else if (/\.remote\.(ts|js)$/.test(e.name)) {
					const stem = full.replace(/\.(ts|js)$/, '');
					if (fs.existsSync(stem + '.rs')) {
						throw new Error(`${posix(stem)} has remote functions in both ${path.basename(stem)}.rs and ${e.name}: keep one`);
					}
					out.push({ prefix: posix(path.relative(src, stem)).replace(/\.remote$/, ''), file: posix(full) });
				}
			}
		};
		walk(src);
		return out.sort((a, b) => (a.prefix < b.prefix ? -1 : 1));
	}

	/** @param {string | undefined} importer */
	function is_server_only(importer) {
		if (!importer) return false;
		if (importer === '\0' + SERVER_ENTRY) return true;
		const file = posix(importer.replace(/\?.*$/, ''));
		return /\.(remote|server)\.(ts|js)$/.test(file) || file.startsWith(posix(path.join(opts.lib, 'server')) + '/');
	}

	/**
	 * @param {string} file
	 * @param {'client' | 'server'} consumer
	 */
	function remote_module(file, consumer) {
		const src = path.dirname(opts.lib);
		const rust = file.endsWith('.rs');
		const id_prefix = posix(path.relative(src, file)).replace(/\.remote\.(rs|ts|js)$/, '');
		const runtime_module = posix(path.join(runtime, consumer === 'server' ? 'app/remote.server.js' : 'app/remote.client.svelte.js'));
		const source = fs.readFileSync(file, 'utf8');
		const functions = rust ? scan_remote_functions(source) : scan_js_remote_functions(source, file);
		const kinds = [...new Set(functions.map((f) => f.kind))];
		const lines = [`import { ${kinds.join(', ')} } from ${JSON.stringify(runtime_module)};`];
		for (const f of functions) {
			const id = JSON.stringify(`${id_prefix}/${f.name}`);
			// Forms in `*.remote.ts` take SvelteKit's typed field names, which Rust forms do not.
			const args = f.kind === 'form' && !rust ? `${id}, undefined, { callback: null, schema: null, typed: true }` : id;
			lines.push(`export const ${f.name} = ${f.kind}(${args});`);
		}
		return lines.join('\n');
	}

	function remote_schema_ids() {
		/** @type {string[]} */
		const ids = [];
		for (const { id, file } of remote_schema_files()) {
			const source = fs.readFileSync(file, 'utf8');
			for (const m of source.matchAll(/\bexport\s+(?:const|let|var|function)\s+(\w+)/g)) ids.push(`${id}/${m[1]}`);
			for (const m of source.matchAll(/\bexport\s*\{([^}]*)\}/g)) {
				for (const part of m[1].split(',')) {
					const name = part.trim().split(/\s+as\s+/).pop();
					if (name) ids.push(`${id}/${name}`);
				}
			}
		}
		return ids.sort();
	}

	function client_manifest() {
		const { nodes, routes, matchers } = scan();
		const default_layout = posix(path.join(runtime, 'components/layout.svelte'));
		const default_error = posix(path.join(runtime, 'components/error.svelte'));
		const node_loaders = nodes.map((node) => {
			const component = node.component
				? abs(node.component)
				: node.kind === 'error'
					? default_error
					: default_layout;
			const imports = [`import(${JSON.stringify(component)})`];
			if (node.universal) imports.push(`import(${JSON.stringify(abs(node.universal))})`);
			return `() => Promise.all([${imports.join(', ')}]).then(([c, u]) => ({ component: c.default, module: c, universal: u ?? null }))`;
		});
		const server_loads = nodes
			.filter((n) => n.server && /\bpub\s+(async\s+)?fn\s+load\b/.test(fs.readFileSync(path.resolve(cwd, n.server), 'utf8')))
			.map((n) => n.index);
		const client_hooks = hook_file(opts.hooks.client);
		const universal_hooks = hook_file(opts.hooks.universal);
		const lines = [];
		if (client_hooks) lines.push(`import * as client_hooks from ${JSON.stringify(posix(client_hooks))};`);
		if (universal_hooks) lines.push(`import * as universal_hooks from ${JSON.stringify(posix(universal_hooks))};`);
		Object.values(matchers).forEach((file, i) => {
			lines.push(`import * as matcher_${i} from ${JSON.stringify(abs(file))};`);
		});
		lines.push(`export const nodes = [\n\t${node_loaders.join(',\n\t')}\n];`);
		lines.push(
			`export const routes = ${JSON.stringify(
				routes
					.filter((r) => r.page !== null)
					.map((r) => ({ id: r.id, pattern: r.pattern, params: r.params, layouts: r.layouts, errors: r.errors, page: r.page }))
			)};`
		);
		lines.push(
			`export const matchers = { ${Object.keys(matchers)
				.map((name, i) => `${JSON.stringify(name)}: matcher_${i}`)
				.join(', ')} };`
		);
		lines.push(
			`export const hooks = { ${[
				client_hooks ? '...client_hooks' : '',
				universal_hooks ? 'reroute: universal_hooks.reroute, transport: universal_hooks.transport' : ''
			]
				.filter(Boolean)
				.join(', ')} };`
		);
		lines.push(`export const server_loads = ${JSON.stringify(server_loads)};`);
		lines.push(`export const version = ${JSON.stringify(version)};`);
		lines.push(`export const version_poll_interval = ${JSON.stringify(opts.version.pollInterval)};`);
		lines.push(`export const service_worker = ${JSON.stringify(!!service_worker_file() && opts.registerServiceWorker)};`);
		return lines.join('\n');
	}

	function server_entry() {
		const { nodes, routes, matchers } = scan();
		const default_layout = posix(path.join(runtime, 'components/layout.svelte'));
		const default_error = posix(path.join(runtime, 'components/error.svelte'));
		const lines = [`import ${JSON.stringify(posix(path.join(runtime, 'server/polyfills.js')))};`];
		const entries = nodes.map((node, i) => {
			const component = node.component
				? abs(node.component)
				: node.kind === 'error'
					? default_error
					: default_layout;
			lines.push(`import * as c${i} from ${JSON.stringify(component)};`);
			if (node.universal) lines.push(`import * as u${i} from ${JSON.stringify(abs(node.universal))};`);
			return `{ component: c${i}.default, universal: ${node.universal ? `u${i}` : 'null'} }`;
		});
		const matcher_entries = Object.entries(matchers).map(([name, file], i) => {
			lines.push(`import * as m${i} from ${JSON.stringify(abs(file))};`);
			return `${JSON.stringify(name)}: m${i}`;
		});
		const universal_hooks = hook_file(opts.hooks.universal);
		if (universal_hooks) lines.push(`import * as hooks from ${JSON.stringify(posix(universal_hooks))};`);
		const schema_entries = remote_schema_files().map(({ id, file }, i) => {
			lines.push(`import * as s${i} from ${JSON.stringify(posix(file))};`);
			return `${JSON.stringify(id)}: s${i}`;
		});
		const remote_entries = js_remote_files().map(({ prefix, file }, i) => {
			lines.push(`import * as r${i} from ${JSON.stringify(file)};`);
			const kinds = Object.fromEntries(scan_js_remote_functions(fs.readFileSync(file, 'utf8'), file).map((f) => [f.name, f.kind]));
			return `{ prefix: ${JSON.stringify(prefix)}, module: r${i}, kinds: ${JSON.stringify(kinds)} }`;
		});
		const route_list = routes.map((r) => ({ id: r.id, pattern: r.pattern, params: r.params }));
		const server = JSON.stringify(posix(path.join(runtime, 'server/index.js')));
		lines.push(`import { init } from ${server};`);
		lines.push(
			`init({ nodes: [${entries.join(', ')}], routes: ${JSON.stringify(route_list)}, matchers: { ${matcher_entries.join(', ')} }, hooks: ${universal_hooks ? 'hooks' : '{}'}, schemas: { ${schema_entries.join(', ')} }, remotes: [${remote_entries.join(', ')}] });`
		);
		lines.push(`export { render, node_options, match_param, reroute, entries, validate_remote, call_remote } from ${server};`);
		return lines.join('\n');
	}

	function app_manifest_module() {
		const { routes } = scan();
		const client_dir = path.join(opts.out, 'client');
		const assets = list_files(opts.static).map((file) => ({ path: file }));
		const immutable = fs.existsSync(path.join(client_dir, '_app/immutable'))
			? list_files(path.join(client_dir, '_app/immutable')).map((file) => ({ path: `_app/immutable/${file}` }))
			: [];
		const manifest_routes = routes.map((r) => ({
			id: r.id,
			page: r.page !== null,
			endpoint: r.endpoint !== null
		}));
		return [
			`export const immutable = ${JSON.stringify(immutable)};`,
			`export const assets = ${JSON.stringify(assets)};`,
			`export const prerendered = [];`,
			`export const routes = ${JSON.stringify(manifest_routes)};`
		].join('\n');
	}

	function write_manifest() {
		const { nodes, routes, matchers } = scan();
		const client_dir = path.join(opts.out, 'client');
		const vite_manifest_file = path.join(client_dir, '.vite/manifest.json');
		// Without a client build, the browser loads modules from the dev server.
		const vite_manifest = fs.existsSync(vite_manifest_file) ? JSON.parse(fs.readFileSync(vite_manifest_file, 'utf8')) : {};

		/** @param {string} key @param {Set<string>} js @param {Set<string>} css @param {Set<string>} seen */
		const collect = (key, js, css, seen = new Set()) => {
			if (seen.has(key)) return;
			seen.add(key);
			const chunk = vite_manifest[key];
			if (!chunk) return;
			js.add(chunk.file);
			for (const c of chunk.css ?? []) css.add(c);
			for (const imp of chunk.imports ?? []) collect(imp, js, css, seen);
		};
		const key_for = (/** @type {string} */ file) => {
			const rel = posix(path.relative(cwd, file));
			if (vite_manifest[rel]) return rel;
			return Object.keys(vite_manifest).find((k) => posix(path.resolve(cwd, k)) === posix(file)) ?? rel;
		};

		const default_layout = path.join(runtime, 'components/layout.svelte');
		const default_error = path.join(runtime, 'components/error.svelte');

		const start_key = Object.keys(vite_manifest).find((k) => vite_manifest[k].isEntry && vite_manifest[k].name === 'start');
		if (!start_key && !ssr_only) throw new Error('Client build produced no start entry');
		const start_js = new Set();
		const start_css = new Set();
		if (start_key) collect(start_key, start_js, start_css);

		const out_nodes = nodes.map((node) => {
			const js = new Set();
			const css = new Set();
			const component = node.component
				? path.resolve(cwd, node.component)
				: node.kind === 'error'
					? default_error
					: default_layout;
			collect(key_for(component), js, css);
			if (node.universal) collect(key_for(path.resolve(cwd, node.universal)), js, css);
			const { options, dynamic } = node.universal
				? static_page_options(fs.readFileSync(path.resolve(cwd, node.universal), 'utf8'))
				: { options: {}, dynamic: false };
			return {
				index: node.index,
				kind: node.kind,
				id: node.id,
				component: node.component,
				universal: node.universal,
				options,
				options_dynamic: dynamic,
				server: node.server,
				imports: [...js].filter((f) => !start_js.has(f)),
				css: [...css]
			};
		});

		const template = (/** @type {string} */ file, /** @type {string} */ fallback) =>
			fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : fallback;

		const static_public = resolve_static_public_env(env_config, loadEnv(mode, cwd, ''));
		/** @type {Record<string, string>} */
		const static_public_env = {};
		for (const [k, v] of Object.entries(static_public)) {
			if (v !== undefined) static_public_env[k] = String(v);
		}

		const manifest = {
			version,
			base: opts.paths.base,
			assets: opts.paths.assets,
			public_prefix: opts.publicPrefix,
			public_env: env_config.public_dynamic,
			static_public_env,
			app_template: template(opts.appTemplate, DEFAULT_APP_TEMPLATE),
			error_template: template(opts.errorTemplate, DEFAULT_ERROR_TEMPLATE),
			nodes: out_nodes,
			routes,
			matchers: Object.keys(matchers),
			client: {
				start: start_key ? vite_manifest[start_key].file : '',
				imports: [...start_js],
				css: [...start_css]
			},
			reroute: !!hook_file(opts.hooks.universal) && /\bexport\s+(const|function|async\s+function)\s+reroute\b/.test(fs.readFileSync(/** @type {string} */ (hook_file(opts.hooks.universal)), 'utf8')),
			relative: opts.paths.relative,
			remote_schemas: remote_schema_ids(),
			js_remotes: js_remote_files().flatMap(({ prefix, file }) =>
				scan_js_remote_functions(fs.readFileSync(file, 'utf8'), file).map((f) => ({ id: `${prefix}/${f.name}`, kind: f.kind }))
			),
			adapter: options.adapter ?? { name: 'binary' },
			ssr: 'server/ssr.js',
			ssr_hash: hash_file(path.join(opts.out, 'server/ssr.js'))
		};

		if (fs.existsSync(opts.static)) copy_dir(opts.static, client_dir);
		const ssr_assets = path.join(opts.out, 'server/_app/immutable/assets');
		if (ssr_only && fs.existsSync(ssr_assets)) {
			copy_dir(ssr_assets, path.join(client_dir, '_app/immutable/assets'));
		}
		fs.mkdirSync(path.join(client_dir, '_app'), { recursive: true });
		fs.writeFileSync(path.join(client_dir, '_app/version.json'), JSON.stringify({ version }));
		fs.writeFileSync(path.join(opts.out, 'manifest.json'), JSON.stringify(manifest, null, '\t'));
	}

	return [svelte(options.svelte ?? {}), core];
}

const REMOTE_PREFIX = 'svelterust-remote:';
const REMOTE_EXTENSIONS = ['.rs', '.ts', '.js'];

const JS_REMOTE_KINDS = { query: 'query', command: 'command', form: 'form', prerender: 'prerender' };

/**
 * SvelteKit requires the form `export const name = query(...)`, so a text scan is enough.
 *
 * @param {string} source
 * @param {string} file for errors
 */
export function scan_js_remote_functions(source, file) {
	const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '');
	/** @type {Record<string, string>} */
	const locals = {};
	for (const m of code.matchAll(/\bimport\s*\{([^}]*)\}\s*from\s*['"]\$app\/server['"]/g)) {
		for (const part of m[1].split(',')) {
			const [imported, local = imported] = part.trim().split(/\s+as\s+/).map((x) => x.trim());
			if (imported in JS_REMOTE_KINDS) locals[local] = /** @type {any} */ (JS_REMOTE_KINDS)[imported];
		}
	}
	/** @type {{ kind: string, name: string }[]} */
	const out = [];
	for (const m of code.matchAll(/\bexport\s+(?:const|let|var)\s+(\w+)\s*(?::[^=]+)?=\s*([\w$]+)(\.batch|\.live)?\s*(?:<[^(]*>)?\s*\(/g)) {
		const kind = locals[m[2]];
		if (!kind) continue;
		if (m[3] && kind !== 'query') throw new Error(`${file}: ${m[2]}${m[3]} is not a remote function`);
		if (m[3] === '.live') {
			throw new Error(
				`${file}: query.live in a *.remote.ts file runs only in SvelteKit mode. Write \`${m[1]}\` in a *.remote.rs file, in \`pub mod query_live\``
			);
		}
		out.push({ name: m[1], kind: m[3] ? 'query_batch' : kind });
	}
	if (/\bexport\s*\{|\bexport\s+default\b|\bexport\s+(async\s+)?function\b/.test(code)) {
		throw new Error(`${file}: a remote file may only export remote functions, as \`export const name = query(...)\``);
	}
	return out;
}

/**
 * Only names and kinds are needed here. The build script parses the file fully.
 *
 * @param {string} source
 */
export function scan_remote_functions(source) {
	const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '');
	/** @type {{ kind: string, name: string }[]} */
	const out = [];
	const mod_re = /\bpub\s+mod\s+(query_batch|query_live|query|command|form|prerender|socket)\s*\{/g;
	for (const m of code.matchAll(mod_re)) {
		let depth = 1;
		let i = /** @type {number} */ (m.index) + m[0].length;
		const start = i;
		while (i < code.length && depth > 0) {
			if (code[i] === '{') depth++;
			else if (code[i] === '}') depth--;
			i++;
		}
		const body = code.slice(start, i - 1);
		let nested = 0;
		let top = '';
		for (const ch of body) {
			if (ch === '{') nested++;
			if (nested === 0) top += ch;
			if (ch === '}') nested--;
		}
		for (const f of top.matchAll(/\bpub\s+(?:async\s+)?fn\s+(?:r#)?(\w+)/g)) {
			out.push({ kind: m[1], name: f[1] });
		}
	}
	return out;
}

/** @param {string} file */
function hash_file(file) {
	return createHash('sha256').update(fs.readFileSync(file)).digest('hex').slice(0, 16);
}

/** @param {string} dir @returns {string[]} */
function list_files(dir) {
	if (!fs.existsSync(dir)) return [];
	/** @type {string[]} */
	const out = [];
	const walk = (/** @type {string} */ d, /** @type {string} */ prefix) => {
		for (const e of fs.readdirSync(d, { withFileTypes: true })) {
			if (e.isDirectory()) walk(path.join(d, e.name), prefix + e.name + '/');
			else out.push(prefix + e.name);
		}
	};
	walk(dir, '');
	return out.sort();
}

/** @param {Options} options @param {string} cwd */
function resolve_options(options, cwd) {
	const r = (/** @type {string} */ p) => posix(path.resolve(cwd, p));
	return {
		routes: r(options.routes ?? 'src/routes'),
		params: r(options.params ?? 'src/params'),
		lib: r(options.lib ?? 'src/lib'),
		static: r(options.static ?? 'static'),
		out: r(process.env.SVELTERUST_OUT ?? options.out ?? 'build'),
		appTemplate: r(options.appTemplate ?? 'src/app.html'),
		errorTemplate: r(options.errorTemplate ?? 'src/error.html'),
		hooks: {
			client: r(options.hooks?.client ?? 'src/hooks.client'),
			universal: r(options.hooks?.universal ?? 'src/hooks')
		},
		serviceWorker: r(options.serviceWorker ?? 'src/service-worker'),
		paths: {
			base: options.paths?.base ?? '',
			assets: options.paths?.assets ?? '',
			relative: options.paths?.relative ?? true
		},
		version: { name: options.version?.name, pollInterval: options.version?.pollInterval ?? 0 },
		registerServiceWorker: options.registerServiceWorker ?? true,
		publicPrefix: options.publicPrefix ?? 'PUBLIC_'
	};
}

const DEFAULT_APP_TEMPLATE = `<!doctype html>
<html lang="en">
	<head>
		<meta charset="utf-8" />
		<meta name="viewport" content="width=device-width, initial-scale=1" />
		%sveltekit.head%
	</head>
	<body data-sveltekit-preload-data="hover">
		<div style="display: contents">%sveltekit.body%</div>
	</body>
</html>
`;

const DEFAULT_ERROR_TEMPLATE = `<!doctype html>
<html lang="en">
	<head>
		<meta charset="utf-8" />
		<title>%sveltekit.error.message%</title>
	</head>
	<body>
		<h1>%sveltekit.status%</h1>
		<p>%sveltekit.error.message%</p>
	</body>
</html>
`;

export default svelterust;
