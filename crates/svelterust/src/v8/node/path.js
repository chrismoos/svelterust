// POSIX paths only.
export const sep = '/';
export const delimiter = ':';

function normalize_parts(parts, absolute) {
	const out = [];
	for (const part of parts) {
		if (!part || part === '.') continue;
		if (part === '..') {
			if (out.length && out[out.length - 1] !== '..') out.pop();
			else if (!absolute) out.push('..');
		} else out.push(part);
	}
	return out;
}

export function normalize(path) {
	if (path === '') return '.';
	const absolute = path.startsWith('/');
	const trailing = path.endsWith('/');
	let out = normalize_parts(path.split('/'), absolute).join('/');
	if (!out && !absolute) out = '.';
	if (out && trailing) out += '/';
	return (absolute ? '/' : '') + out;
}

export const isAbsolute = (path) => path.startsWith('/');

export function join(...parts) {
	const joined = parts.filter((p) => p !== '').join('/');
	return joined ? normalize(joined) : '.';
}

export function resolve(...parts) {
	let path = '';
	for (let i = parts.length - 1; i >= 0 && !path.startsWith('/'); i--) {
		if (parts[i]) path = path ? `${parts[i]}/${path}` : parts[i];
	}
	if (!path.startsWith('/')) path = `${globalThis.process.cwd()}/${path}`;
	const out = '/' + normalize_parts(path.split('/'), true).join('/');
	return out;
}

export function relative(from, to) {
	const a = resolve(from).split('/').filter(Boolean);
	const b = resolve(to).split('/').filter(Boolean);
	let i = 0;
	while (i < a.length && i < b.length && a[i] === b[i]) i++;
	return [...Array(a.length - i).fill('..'), ...b.slice(i)].join('/');
}

export function dirname(path) {
	if (!path) return '.';
	const trimmed = path.length > 1 ? path.replace(/\/+$/, '') : path;
	const i = trimmed.lastIndexOf('/');
	if (i < 0) return '.';
	if (i === 0) return '/';
	return trimmed.slice(0, i);
}

export function basename(path, ext) {
	const trimmed = path.length > 1 ? path.replace(/\/+$/, '') : path;
	let base = trimmed.slice(trimmed.lastIndexOf('/') + 1);
	if (ext && base.endsWith(ext) && base !== ext) base = base.slice(0, -ext.length);
	return base;
}

export function extname(path) {
	const base = basename(path);
	const i = base.lastIndexOf('.');
	return i <= 0 ? '' : base.slice(i);
}

export function parse(path) {
	const root = path.startsWith('/') ? '/' : '';
	const base = basename(path);
	const ext = extname(path);
	return { root, dir: dirname(path) === '.' && !path.includes('/') ? '' : dirname(path), base, ext, name: ext ? base.slice(0, -ext.length) : base };
}

export function format(p) {
	const dir = p.dir || p.root || '';
	const base = p.base || `${p.name ?? ''}${p.ext ?? ''}`;
	return dir ? (dir.endsWith('/') ? dir + base : `${dir}/${base}`) : base;
}

export const toNamespacedPath = (path) => path;

const path = { sep, delimiter, normalize, isAbsolute, join, resolve, relative, dirname, basename, extname, parse, format, toNamespacedPath };
path.posix = path;
export const posix = path;
export default path;
