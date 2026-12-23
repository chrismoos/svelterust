// Only for code that imports `node:http` without using it.
import { EventEmitter } from 'node:events';
import { unavailable } from './unavailable.js';

export const METHODS = ['DELETE', 'GET', 'HEAD', 'OPTIONS', 'PATCH', 'POST', 'PUT'];

export const STATUS_CODES = {
	200: 'OK', 201: 'Created', 204: 'No Content', 301: 'Moved Permanently', 302: 'Found',
	303: 'See Other', 304: 'Not Modified', 307: 'Temporary Redirect', 308: 'Permanent Redirect',
	400: 'Bad Request', 401: 'Unauthorized', 403: 'Forbidden', 404: 'Not Found',
	405: 'Method Not Allowed', 500: 'Internal Server Error', 502: 'Bad Gateway',
	503: 'Service Unavailable'
};

export class Agent extends EventEmitter {
	/** @param {any} [options] */
	constructor(options) {
		super();
		this.options = options ?? {};
	}

	destroy() {}
}

export const globalAgent = new Agent();

export class IncomingMessage extends EventEmitter {}

export class OutgoingMessage extends EventEmitter {}

export class ServerResponse extends OutgoingMessage {}

export class ClientRequest extends OutgoingMessage {}

export class Server extends EventEmitter {}

export function request() {
	throw unavailable('node:http request');
}

export function get() {
	throw unavailable('node:http get');
}

export function createServer() {
	throw unavailable('node:http createServer');
}

export default {
	METHODS,
	STATUS_CODES,
	Agent,
	globalAgent,
	IncomingMessage,
	OutgoingMessage,
	ServerResponse,
	ClientRequest,
	Server,
	request,
	get,
	createServer
};
