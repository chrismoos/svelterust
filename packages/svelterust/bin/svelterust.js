#!/usr/bin/env node
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const cwd = process.cwd();
const [command = 'help', ...rest] = process.argv.slice(2);
const require = createRequire(path.join(cwd, 'package.json'));

function vite_bin() {
	const pkg = require.resolve('vite/package.json');
	return path.join(path.dirname(pkg), 'bin/vite.js');
}

/** @param {string} cmd @param {string[]} args @param {Record<string, string>} [env] */
function run(cmd, args, env = {}) {
	return spawn(cmd, args, { cwd, stdio: 'inherit', env: { ...process.env, ...env } });
}

/** @param {import('node:child_process').ChildProcess | null} child */
function stop_child(child) {
	if (!child || child.exitCode !== null || child.signalCode !== null) return;
	child.kill('SIGTERM');
}

/**
 * The server runs as a direct child, because stopping `cargo run` can leave it running.
 *
 * @param {string[]} args extra `cargo build` arguments
 * @returns {Promise<string | null>}
 */
function cargo_build(args) {
	return new Promise((resolve) => {
		const child = spawn('cargo', ['build', '--message-format=json-render-diagnostics', ...args], {
			cwd,
			stdio: ['ignore', 'pipe', 'inherit'],
			// The dev server does not use `build/`.
			env: { ...process.env, SVELTERUST_WEB_BUILD: 'skip' }
		});
		/** @type {string | null} */
		let executable = null;
		let buffer = '';
		child.stdout.on('data', (chunk) => {
			buffer += chunk;
			let newline;
			while ((newline = buffer.indexOf('\n')) !== -1) {
				const line = buffer.slice(0, newline);
				buffer = buffer.slice(newline + 1);
				try {
					const message = JSON.parse(line);
					if (message.reason === 'compiler-artifact' && message.executable && message.target?.kind?.includes('bin')) {
						executable = message.executable;
					}
				} catch {
					// Not a cargo message.
				}
			}
		});
		child.on('exit', (code) => resolve(code === 0 ? executable : null));
	});
}

/** @param {string} dir */
function route_files(dir) {
	/** @type {string[]} */
	const out = [];
	const walk = (/** @type {string} */ d) => {
		if (!fs.existsSync(d)) return;
		for (const e of fs.readdirSync(d, { withFileTypes: true })) {
			if (e.isDirectory()) walk(path.join(d, e.name));
			else if (e.name.startsWith('+')) out.push(path.join(d, e.name));
		}
	};
	walk(dir);
	return out.sort().join('\n');
}

/** @param {import('node:child_process').ChildProcess} child */
function done(child) {
	return new Promise((resolve) => child.on('exit', (code) => resolve(code ?? 1)));
}

/** @param {string} msg */
function log(msg) {
	console.log(`\x1b[35m[svelterust]\x1b[0m ${msg}`);
}

/**
 * A release binary embeds the build it was compiled with, so these runs read the new build from
 * disk.
 */
const from_disk = { SVELTERUST_BUILD_DIR: 'build' };

async function build() {
	log('building the web app');
	if ((await done(run(process.execPath, [vite_bin(), 'build', ...rest]))) !== 0) process.exit(1);
	const manifest = JSON.parse(fs.readFileSync(path.join(cwd, 'build/manifest.json'), 'utf8'));
	if (manifest.adapter?.name === 'static') {
		log(`writing a static site into ${manifest.adapter.pages}`);
		const args = ['run', '-q', '--release', '--', 'export', manifest.adapter.pages];
		if (manifest.adapter.fallback) args.push('--fallback', manifest.adapter.fallback);
		if ((await done(run('cargo', args, from_disk))) !== 0) process.exit(1);
		log(`done. ${manifest.adapter.pages} is the whole site.`);
		return;
	}
	log('prerendering');
	if ((await done(run('cargo', ['run', '-q', '--release', '--', 'prerender'], from_disk))) !== 0) process.exit(1);
	log('building the release binary');
	if ((await done(run('cargo', ['build', '--release']))) !== 0) process.exit(1);
	log('done. The binary under target/release is the whole app.');
}

async function dev() {
	// Release builds embed `build/`, so development builds must not replace it.
	const dev_out = '.svelterust/build-dev';
	const manifest = path.join(cwd, dev_out, 'manifest.json');
	const routes = path.join(cwd, 'src/routes');
	/** @type {import('node:child_process').ChildProcess | null} */
	let vite = null;
	/** @type {import('node:child_process').ChildProcess | null} */
	let server = null;
	let stopping = false;

	const vite_port = Number(process.env.VITE_PORT ?? 5173);
	const vite_url = `http://127.0.0.1:${vite_port}`;
	/** @type {import('node:child_process').ChildProcess | null} */
	let dev_server = null;

	// The dev server serves the client modules, and the watch build updates the server bundle.
	const start_vite = () => {
		stop_child(vite);
		stop_child(dev_server);
		vite = run(process.execPath, [vite_bin(), 'build', '--watch', '--mode', 'development'], {
			SVELTERUST_SSR_ONLY: '1',
			SVELTERUST_OUT: dev_out
		});
		dev_server = run(process.execPath, [vite_bin(), '--port', String(vite_port), '--strictPort', '--host', '127.0.0.1'], {
			SVELTERUST_VITE: vite_url
		});
	};

	let generation = 0;
	const start_server = async () => {
		const mine = ++generation;
		const executable = await cargo_build(rest);
		if (mine !== generation || stopping) return;
		if (!executable) {
			log('the build failed, waiting for changes');
			return;
		}
		if (server && server.exitCode === null && server.signalCode === null) {
			const old = server;
			await new Promise((resolve) => {
				old.once('exit', resolve);
				stop_child(old);
			});
		}
		if (mine !== generation || stopping) return;
		server = run(executable, [], { SVELTERUST_DEV: '1', SVELTERUST_VITE: vite_url, SVELTERUST_BUILD_DIR: dev_out });
		server.on('exit', (code) => {
			if (!stopping && code !== null && code !== 0) log(`server exited with ${code}, waiting for changes`);
		});
	};

	log('starting vite build --watch');
	start_vite();
	const started = Date.now();
	while (!fs.existsSync(manifest) || fs.statSync(manifest).mtimeMs < started) {
		if (vite && (vite.exitCode !== null || vite.signalCode !== null)) {
			log('vite build exited before writing manifest.json');
			stop_child(dev_server);
			process.exit(vite.exitCode ?? 1);
		}
		await new Promise((r) => setTimeout(r, 200));
	}
	log('starting the Rust server');
	start_server();

	/** @type {ReturnType<typeof setTimeout> | undefined} */
	let rust_timer;
	/** @type {ReturnType<typeof setTimeout> | undefined} */
	let vite_timer;
	const watch = (/** @type {string} */ dir, /** @type {(file: string, event: string) => void} */ fn) => {
		if (fs.existsSync(dir)) fs.watch(dir, { recursive: true }, (event, file) => file && fn(file.toString(), event));
	};

	let known_routes = route_files(routes);
	watch(path.join(cwd, 'src'), (file) => {
		if (file.endsWith('.rs')) {
			clearTimeout(rust_timer);
			rust_timer = setTimeout(() => {
				log(`${file} changed, restarting the Rust server`);
				start_server();
			}, 150);
		}
		clearTimeout(vite_timer);
		vite_timer = setTimeout(() => {
			const now = route_files(routes);
			if (now === known_routes) return;
			known_routes = now;
			log('a route was added or removed, restarting vite and the Rust server');
			start_vite();
			start_server();
		}, 200);
	});
	for (const file of ['Cargo.toml', 'build.rs']) {
		const full = path.join(cwd, file);
		if (fs.existsSync(full)) {
			fs.watch(full, () => {
				clearTimeout(rust_timer);
				rust_timer = setTimeout(start_server, 150);
			});
		}
	}

	const stop = () => {
		stopping = true;
		stop_child(vite);
		stop_child(dev_server);
		stop_child(server);
		process.exit(0);
	};
	process.on('SIGINT', stop);
	process.on('SIGTERM', stop);
}

async function sync() {
	const vite = await import(require.resolve('vite'));
	await vite.resolveConfig({ root: cwd }, 'build');
	log('wrote .svelterust/tsconfig.json');
	if ((await done(run('cargo', ['run', '-q', '--release', ...rest, '--', 'codegen']))) !== 0) process.exit(1);
}

async function preview() {
	await build();
	const manifest = JSON.parse(fs.readFileSync(path.join(cwd, 'build/manifest.json'), 'utf8'));
	if (manifest.adapter?.name === 'static') {
		log(`the site is in ${manifest.adapter.pages}; serve it with any static file server`);
		return;
	}
	await done(run('cargo', ['run', '--release', '-q']));
}

/** `cargo fmt` does not see files that `include!` adds. */
const ROUTE_FILE = /^(\+.*\.rs|.*\.remote\.rs|hooks\.server\.rs)$/;
const SKIPPED_DIRS = new Set(['node_modules', 'target', 'build', '.git', '.svelterust']);

/** @param {string} dir @returns {string[]} */
function rust_route_files(dir) {
	if (!fs.existsSync(dir)) return [];
	return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) return SKIPPED_DIRS.has(entry.name) ? [] : rust_route_files(full);
		return ROUTE_FILE.test(entry.name) ? [full] : [];
	});
}

function rust_edition() {
	if (process.env.RUSTFMT_EDITION) return process.env.RUSTFMT_EDITION;
	const read = (/** @type {string} */ dir) => {
		const manifest = path.join(dir, 'Cargo.toml');
		return fs.existsSync(manifest) ? fs.readFileSync(manifest, 'utf8') : '';
	};
	const own = read(cwd);
	const declared = /^edition\s*=\s*"(\d+)"/m.exec(own);
	if (declared) return declared[1];
	if (/^edition\.workspace\s*=\s*true/m.test(own)) {
		for (let dir = path.dirname(cwd); dir !== path.dirname(dir); dir = path.dirname(dir)) {
			const inherited = /^\[workspace\.package\][^[]*?^edition\s*=\s*"(\d+)"/ms.exec(read(dir));
			if (inherited) return inherited[1];
		}
	}
	return '2024';
}

async function fmt() {
	const check = rest.includes('--check');
	const dirs = rest.filter((arg) => arg !== '--check');
	const files = (dirs.length ? dirs : ['src']).flatMap((dir) => rust_route_files(path.resolve(cwd, dir))).sort();
	if (files.length === 0) {
		log('no Rust route files to format');
		return;
	}
	const args = ['--edition', rust_edition(), ...(check ? ['--check'] : []), ...files];
	if ((await done(run('rustfmt', args))) !== 0) process.exit(1);
}

switch (command) {
	case 'fmt':
		await fmt();
		break;
	case 'sync':
		await sync();
		break;
	case 'preview':
		await preview();
		break;
	case 'dev':
		await dev();
		break;
	case 'build':
		await build();
		break;
	default:
		console.log(`Usage: svelterust <command>

  dev     Rebuild the web app on change, restart the Rust server on Rust changes,
          and reload open pages. Extra arguments go to cargo build.
  build   vite build, prerender, then cargo build --release, or a static site with
          the static adapter.
  sync    write .svelterust/tsconfig.json and the generated types, like svelte-kit sync.
  preview build, then run the release binary.
  fmt     format the Rust route files, which cargo fmt cannot reach. --check reports
          instead of rewriting. Arguments name the directories to search (default: src).`);
}
