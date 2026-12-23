// The engine has no workers.
import { unavailable } from './unavailable.js';

export const isMainThread = true;
export const parentPort = null;
export const threadId = 0;
export const workerData = null;

export class Worker {
	constructor() {
		throw unavailable('node:worker_threads Worker');
	}
}

export class MessageChannel {
	constructor() {
		throw unavailable('node:worker_threads MessageChannel');
	}
}

export default { isMainThread, parentPort, threadId, workerData, Worker, MessageChannel };
