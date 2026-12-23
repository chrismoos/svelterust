/**
 * One render phase runs at a time per engine, so a module-level value is safe.
 *
 * @typedef {{
 *   page: {
 *     url: URL,
 *     params: Record<string, string>,
 *     route: { id: string | null },
 *     status: number,
 *     error: App.Error | null,
 *     data: Record<string, any>,
 *     form: any,
 *   },
 *   env: Record<string, string>,
 *   fetch: typeof fetch,
 *   remote: Record<string, any>,
 *   remote_form: { id: string, result: any } | null,
 * }} ServerContext
 */

/** @type {ServerContext | null} */
let current = null;

/** @param {ServerContext | null} ctx */
export function set_server_context(ctx) {
	current = ctx;
}

export function server_context() {
	if (!current) throw new Error('Page state can only be read while a page renders');
	return current;
}

export function maybe_server_context() {
	return current;
}

export function render_fetch() {
	if (!current) {
		throw new Error('fetch is only available while a page renders. In a load function, use the fetch it receives');
	}
	return current.fetch;
}

/** @param {string} key @param {any} value */
export function record_remote(key, value) {
	if (current) current.remote[key] = value;
}
