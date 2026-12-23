export const URL = globalThis.URL;
export const URLSearchParams = globalThis.URLSearchParams;

export function fileURLToPath(url) {
	const u = typeof url === 'string' ? new URL(url) : url;
	if (u.protocol !== 'file:') throw new TypeError('The URL must be of scheme file');
	return decodeURIComponent(u.pathname);
}

export function pathToFileURL(path) {
	const url = new URL('file://');
	url.pathname = String(path).split('/').map(encodeURIComponent).join('/');
	return url;
}

export const format = (u) => (typeof u === 'string' ? u : String(u.href ?? new URL(u)));
export const parse = (s) => new URL(s);

export default { URL, URLSearchParams, fileURLToPath, pathToFileURL, format, parse };
