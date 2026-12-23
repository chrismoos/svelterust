const listeners = Symbol('listeners');

export class EventEmitter {
	static defaultMaxListeners = 10;

	constructor() {
		this[listeners] = new Map();
	}

	#list(name) {
		this[listeners] ??= new Map();
		let list = this[listeners].get(name);
		if (!list) {
			list = [];
			this[listeners].set(name, list);
		}
		return list;
	}

	on(name, fn) {
		this.emit('newListener', name, fn);
		this.#list(name).push({ fn, once: false });
		return this;
	}

	addListener(name, fn) {
		return this.on(name, fn);
	}

	prependListener(name, fn) {
		this.#list(name).unshift({ fn, once: false });
		return this;
	}

	once(name, fn) {
		this.#list(name).push({ fn, once: true });
		return this;
	}

	prependOnceListener(name, fn) {
		this.#list(name).unshift({ fn, once: true });
		return this;
	}

	off(name, fn) {
		const list = this.#list(name);
		const i = list.findIndex((l) => l.fn === fn);
		if (i >= 0) list.splice(i, 1);
		return this;
	}

	removeListener(name, fn) {
		return this.off(name, fn);
	}

	removeAllListeners(name) {
		if (name === undefined) this[listeners] = new Map();
		else this[listeners]?.delete(name);
		return this;
	}

	emit(name, ...args) {
		const list = this[listeners]?.get(name);
		if (!list || list.length === 0) {
			if (name === 'error') throw args[0] instanceof Error ? args[0] : new Error(`Unhandled error: ${args[0]}`);
			return false;
		}
		for (const l of [...list]) {
			if (l.once) this.off(name, l.fn);
			l.fn.apply(this, args);
		}
		return true;
	}

	listeners(name) {
		return (this[listeners]?.get(name) ?? []).map((l) => l.fn);
	}

	rawListeners(name) {
		return this.listeners(name);
	}

	listenerCount(name) {
		return this[listeners]?.get(name)?.length ?? 0;
	}

	eventNames() {
		return [...(this[listeners]?.keys() ?? [])].filter((n) => this.listenerCount(n) > 0);
	}

	setMaxListeners() {
		return this;
	}

	getMaxListeners() {
		return EventEmitter.defaultMaxListeners;
	}
}

export function once(emitter, name) {
	return new Promise((resolve, reject) => {
		const on_error = (e) => {
			emitter.off('error', on_error);
			reject(e);
		};
		emitter.once(name, (...args) => {
			if (name !== 'error') emitter.off('error', on_error);
			resolve(args);
		});
		if (name !== 'error') emitter.once('error', on_error);
	});
}

export const setMaxListeners = () => {};
export const getEventListeners = (emitter, name) => emitter.listeners(name);
export const errorMonitor = Symbol('events.errorMonitor');

EventEmitter.EventEmitter = EventEmitter;
EventEmitter.once = once;
export default EventEmitter;
