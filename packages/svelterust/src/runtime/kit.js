// Also served as `@sveltejs/kit`.

export class HttpError {
	/** @param {number} status @param {App.Error | string | undefined} body */
	constructor(status, body) {
		this.status = status;
		this.body =
			typeof body === 'string' ? { message: body } : body ?? { message: `Error: ${status}` };
	}
	toString() {
		return JSON.stringify(this.body);
	}
}

export class Redirect {
	/** @param {number} status @param {string} location */
	constructor(status, location) {
		this.status = status;
		this.location = location;
	}
}

export class ActionFailure {
	/** @param {number} status @param {any} data */
	constructor(status, data) {
		this.status = status;
		this.data = data;
	}
}

/**
 * @param {number} status
 * @param {App.Error | string} [body]
 * @returns {never}
 */
export function error(status, body) {
	if (!Number.isInteger(status) || status < 400 || status > 599) {
		throw new Error(`HTTP error status codes must be between 400 and 599, got ${status}`);
	}
	throw new HttpError(status, body);
}

/** @param {unknown} e @param {number} [status] @returns {e is HttpError} */
export function isHttpError(e, status) {
	return e instanceof HttpError && (status === undefined || e.status === status);
}

/**
 * @param {300 | 301 | 302 | 303 | 304 | 305 | 306 | 307 | 308 | number} status
 * @param {string | URL} location
 * @returns {never}
 */
export function redirect(status, location) {
	if (!Number.isInteger(status) || status < 300 || status > 308) {
		throw new Error(`Redirect status codes must be between 300 and 308, got ${status}`);
	}
	throw new Redirect(status, location.toString());
}

/** @param {unknown} e @returns {e is Redirect} */
export function isRedirect(e) {
	return e instanceof Redirect;
}

/** @param {number} status @param {any} [data] */
export function fail(status, data) {
	return new ActionFailure(status, data);
}

/** @param {unknown} e @returns {e is ActionFailure} */
export function isActionFailure(e) {
	return e instanceof ActionFailure;
}

export class ValidationError extends Error {
	/** @param {any[]} issues */
	constructor(issues) {
		super('Invalid form data');
		this.issues = issues;
	}
}

/**
 * @param {...(string | { message: string, path?: (string | number)[] })} issues
 * @returns {never}
 */
export function invalid(...issues) {
	throw new ValidationError(issues);
}

/** @param {any} data @param {ResponseInit} [init] */
export function json(data, init) {
	const headers = new Headers(init?.headers);
	if (!headers.has('content-type')) headers.set('content-type', 'application/json');
	return new Response(JSON.stringify(data), { ...init, headers });
}

/** @param {string} body @param {ResponseInit} [init] */
export function text(body, init) {
	const headers = new Headers(init?.headers);
	if (!headers.has('content-type')) headers.set('content-type', 'text/plain;charset=UTF-8');
	return new Response(body, { ...init, headers });
}

export const VERSION = '0.1.0';
