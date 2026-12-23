import { Buffer } from 'node:buffer';

const ops = globalThis.__svelterust_ops;

function fail(path, error) {
	const e = new Error(`${error.code}: ${error.message}, '${path}'`);
	e.code = error.code;
	e.path = String(path);
	throw e;
}

const to_path = (p) => (p instanceof URL ? decodeURIComponent(p.pathname) : String(p));
const encoding_of = (options) => (typeof options === 'string' ? options : options?.encoding);

class Stats {
	constructor(s) {
		this.size = s.size;
		this.mtimeMs = s.mtime_ms;
		this.mtime = new Date(s.mtime_ms);
		this.mode = s.kind === 'dir' ? 0o40755 : 0o100644;
		this.kind = s.kind;
	}
	isFile() {
		return this.kind === 'file';
	}
	isDirectory() {
		return this.kind === 'dir';
	}
	isSymbolicLink() {
		return false;
	}
}

export function readFileSync(path, options) {
	path = to_path(path);
	const out = ops.op_svelterust_fs_read(path);
	if (out.error) fail(path, out.error);
	const encoding = encoding_of(options);
	return encoding ? new TextDecoder().decode(out.data) : Buffer.from(out.data.buffer, out.data.byteOffset, out.data.byteLength);
}

export function statSync(path, options) {
	path = to_path(path);
	const out = ops.op_svelterust_fs_stat(path);
	if (out.error) {
		if (options?.throwIfNoEntry === false && out.error.code === 'ENOENT') return undefined;
		fail(path, out.error);
	}
	return new Stats(out.stat);
}

export const lstatSync = statSync;

export function accessSync(path) {
	statSync(path);
}

export function existsSync(path) {
	try {
		accessSync(path);
		return true;
	} catch {
		return false;
	}
}

export function readdirSync(path) {
	path = to_path(path);
	const out = ops.op_svelterust_fs_readdir(path);
	if (out.error) fail(path, out.error);
	return out.names;
}

function write(path, data, append) {
	path = to_path(path);
	const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : new Uint8Array(data.buffer ?? data, data.byteOffset ?? 0, data.byteLength);
	const error = ops.op_svelterust_fs_write(path, bytes, append);
	if (error) fail(path, error);
}

export const writeFileSync = (path, data) => write(path, data, false);
export const appendFileSync = (path, data) => write(path, data, true);

export function mkdirSync(path, options) {
	path = to_path(path);
	const error = ops.op_svelterust_fs_mkdir(path, !!options?.recursive);
	if (error) fail(path, error);
}

export function rmSync(path, options) {
	path = to_path(path);
	const error = ops.op_svelterust_fs_remove(path, !!options?.recursive, !!options?.force);
	if (error) fail(path, error);
}

export function unlinkSync(path) {
	path = to_path(path);
	const error = ops.op_svelterust_fs_remove(path, false, false);
	if (error) fail(path, error);
}

export function rmdirSync(path, options) {
	path = to_path(path);
	const error = ops.op_svelterust_fs_remove(path, !!options?.recursive, false);
	if (error) fail(path, error);
}

export function renameSync(from, to) {
	const error = ops.op_svelterust_fs_rename(to_path(from), to_path(to));
	if (error) fail(from, error);
}

export function copyFileSync(from, to) {
	const error = ops.op_svelterust_fs_copy(to_path(from), to_path(to));
	if (error) fail(from, error);
}

export function realpathSync(path) {
	path = to_path(path);
	const out = ops.op_svelterust_fs_realpath(path);
	if (out.error) fail(path, out.error);
	return out.path;
}
realpathSync.native = realpathSync;

const later = (fn) => (...args) => new Promise((resolve, reject) => {
	try {
		resolve(fn(...args));
	} catch (e) {
		reject(e);
	}
});

export const promises = {
	readFile: later(readFileSync),
	writeFile: later(writeFileSync),
	appendFile: later(appendFileSync),
	stat: later(statSync),
	lstat: later(statSync),
	access: later(accessSync),
	readdir: later(readdirSync),
	mkdir: later(mkdirSync),
	rm: later(rmSync),
	unlink: later(unlinkSync),
	rmdir: later(rmdirSync),
	rename: later(renameSync),
	copyFile: later(copyFileSync),
	realpath: later(realpathSync)
};

export const constants = { F_OK: 0, R_OK: 4, W_OK: 2, X_OK: 1 };

export default {
	readFileSync,
	statSync,
	lstatSync,
	accessSync,
	existsSync,
	readdirSync,
	writeFileSync,
	appendFileSync,
	mkdirSync,
	rmSync,
	unlinkSync,
	rmdirSync,
	renameSync,
	copyFileSync,
	realpathSync,
	promises,
	constants
};
