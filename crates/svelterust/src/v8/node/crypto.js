import { Buffer } from 'node:buffer';

const ops = globalThis.__svelterust_ops;
const ALGORITHMS = { sha1: 'SHA-1', sha256: 'SHA-256', sha384: 'SHA-384', sha512: 'SHA-512' };

const to_bytes = (data, encoding) =>
	typeof data === 'string' ? Buffer.from(data, encoding) : new Uint8Array(data.buffer ?? data, data.byteOffset ?? 0, data.byteLength);

function algorithm(name) {
	const found = ALGORITHMS[String(name).toLowerCase().replace('-', '')];
	if (!found) throw new Error(`Digest method not supported: ${name}`);
	return found;
}

class Hash {
	#algorithm;
	#key;
	#chunks = [];
	constructor(name, key) {
		this.#algorithm = algorithm(name);
		this.#key = key;
	}
	update(data, encoding) {
		this.#chunks.push(to_bytes(data, encoding));
		return this;
	}
	digest(encoding) {
		const data = Buffer.concat(this.#chunks);
		const out = this.#key
			? ops.op_svelterust_hmac(this.#algorithm, this.#key, data)
			: ops.op_svelterust_digest(this.#algorithm, data);
		const buffer = Buffer.from(out.buffer, out.byteOffset, out.byteLength);
		return encoding ? buffer.toString(encoding) : buffer;
	}
}

export const createHash = (name) => new Hash(name);
export const createHmac = (name, key) => new Hash(name, to_bytes(key));
export const randomBytes = (size) => {
	const b = Buffer.alloc(size);
	globalThis.crypto.getRandomValues(b);
	return b;
};
export const randomUUID = () => globalThis.crypto.randomUUID();
export const getRandomValues = (array) => globalThis.crypto.getRandomValues(array);
export const webcrypto = globalThis.crypto;
export const subtle = globalThis.crypto.subtle;
export function timingSafeEqual(a, b) {
	if (a.byteLength !== b.byteLength) throw new RangeError('Input buffers must have the same byte length');
	let diff = 0;
	for (let i = 0; i < a.byteLength; i++) diff |= a[i] ^ b[i];
	return diff === 0;
}
export const getHashes = () => Object.keys(ALGORITHMS);
export default { createHash, createHmac, randomBytes, randomUUID, getRandomValues, webcrypto, subtle, timingSafeEqual, getHashes };
