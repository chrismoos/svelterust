import fs from 'node:fs';

/** @param {string} file */
export function existsSync(file) {
	try {
		fs.accessSync(file);
		return true;
	} catch {
		return false;
	}
}

/**
 * Appends in one host call, so that concurrent writers do not lose data.
 *
 * @param {string} file
 * @param {string | Uint8Array} data
 */
export function appendFileSync(file, data) {
	const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
	const error = /** @type {any} */ (globalThis).__svelterust_host.append_file(String(file), bytes);
	if (error) throw new Error(`${file}: ${error}`);
}
