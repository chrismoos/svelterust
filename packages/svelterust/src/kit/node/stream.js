// Node streams do not move data in the engine. This module exists for type checks.
import { EventEmitter } from 'node:events';
import { unavailable } from './unavailable.js';

export class Stream extends EventEmitter {
	pipe() {
		throw unavailable('node:stream pipe');
	}
}

export class Readable extends Stream {
	read() {
		throw unavailable('node:stream Readable');
	}

	/** @param {any} _iterable */
	static from(_iterable) {
		throw unavailable('node:stream Readable.from');
	}
}

export class Writable extends Stream {
	write() {
		throw unavailable('node:stream Writable');
	}

	end() {
		throw unavailable('node:stream Writable');
	}
}

export class Duplex extends Readable {
	write() {
		throw unavailable('node:stream Duplex');
	}

	end() {
		throw unavailable('node:stream Duplex');
	}
}

export class Transform extends Duplex {}

export class PassThrough extends Transform {}

export function pipeline() {
	throw unavailable('node:stream pipeline');
}

export function finished() {
	throw unavailable('node:stream finished');
}

export const promises = { pipeline, finished };

export default Object.assign(Stream, {
	Stream,
	Readable,
	Writable,
	Duplex,
	Transform,
	PassThrough,
	pipeline,
	finished,
	promises
});
