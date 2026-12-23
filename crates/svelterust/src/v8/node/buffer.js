const encoder = new TextEncoder();
const decoder = new TextDecoder();
const HEX = '0123456789abcdef';

function from_string(string, encoding = 'utf8') {
	switch (String(encoding).toLowerCase()) {
		case 'utf8':
		case 'utf-8':
			return encoder.encode(string);
		case 'base64':
		case 'base64url': {
			const normal = string.replace(/-/g, '+').replace(/_/g, '/').replace(/[^A-Za-z0-9+/]/g, '');
			const padded = normal + '='.repeat((4 - (normal.length % 4)) % 4);
			return Uint8Array.from(atob(padded), (c) => c.charCodeAt(0));
		}
		case 'hex': {
			const out = new Uint8Array(string.length >> 1);
			for (let i = 0; i < out.length; i++) out[i] = parseInt(string.slice(i * 2, i * 2 + 2), 16);
			return out;
		}
		case 'latin1':
		case 'binary':
		case 'ascii':
			return Uint8Array.from(string, (c) => c.charCodeAt(0) & 0xff);
		case 'utf16le':
		case 'utf-16le':
		case 'ucs2':
		case 'ucs-2': {
			const out = new Uint8Array(string.length * 2);
			for (let i = 0; i < string.length; i++) {
				const c = string.charCodeAt(i);
				out[i * 2] = c & 0xff;
				out[i * 2 + 1] = c >> 8;
			}
			return out;
		}
		default:
			throw new TypeError(`Unknown encoding: ${encoding}`);
	}
}

/** Node's numeric accessors, as [name, DataView method, byte length, little endian]. */
const ACCESSORS = [
	['UInt8', 'Uint8', 1, false],
	['Int8', 'Int8', 1, false],
	['UInt16LE', 'Uint16', 2, true],
	['UInt16BE', 'Uint16', 2, false],
	['Int16LE', 'Int16', 2, true],
	['Int16BE', 'Int16', 2, false],
	['UInt32LE', 'Uint32', 4, true],
	['UInt32BE', 'Uint32', 4, false],
	['Int32LE', 'Int32', 4, true],
	['Int32BE', 'Int32', 4, false],
	['FloatLE', 'Float32', 4, true],
	['FloatBE', 'Float32', 4, false],
	['DoubleLE', 'Float64', 8, true],
	['DoubleBE', 'Float64', 8, false],
	['BigUInt64LE', 'BigUint64', 8, true],
	['BigUInt64BE', 'BigUint64', 8, false],
	['BigInt64LE', 'BigInt64', 8, true],
	['BigInt64BE', 'BigInt64', 8, false]
];

export class Buffer extends Uint8Array {
	static from(value, encoding_or_offset, length) {
		if (typeof value === 'string') return Buffer.#wrap(from_string(value, encoding_or_offset));
		if (value instanceof ArrayBuffer) return new Buffer(value, encoding_or_offset ?? 0, length ?? value.byteLength - (encoding_or_offset ?? 0));
		if (ArrayBuffer.isView(value)) return Buffer.#wrap(new Uint8Array(value.buffer, value.byteOffset, value.byteLength).slice());
		return Buffer.#wrap(Uint8Array.from(value));
	}

	static #wrap(bytes) {
		return new Buffer(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	}

	static alloc(size, fill = 0) {
		const b = new Buffer(size);
		if (fill) b.fill(typeof fill === 'string' ? fill.charCodeAt(0) : fill);
		return b;
	}

	static allocUnsafe(size) {
		return new Buffer(size);
	}

	static isBuffer(value) {
		return value instanceof Buffer;
	}

	static isEncoding(encoding) {
		return ['utf8', 'utf-8', 'base64', 'base64url', 'hex', 'latin1', 'binary', 'ascii'].includes(String(encoding).toLowerCase());
	}

	static byteLength(value, encoding) {
		return typeof value === 'string' ? from_string(value, encoding).byteLength : value.byteLength;
	}

	static concat(list, total) {
		const length = total ?? list.reduce((n, b) => n + b.length, 0);
		const out = Buffer.alloc(length);
		let offset = 0;
		for (const b of list) {
			out.set(b.subarray(0, Math.min(b.length, length - offset)), offset);
			offset += b.length;
			if (offset >= length) break;
		}
		return out;
	}

	toString(encoding = 'utf8', start = 0, end = this.length) {
		const bytes = this.subarray(start, end);
		switch (String(encoding).toLowerCase()) {
			case 'utf8':
			case 'utf-8':
				return decoder.decode(bytes);
			case 'base64':
				return btoa(String.fromCharCode(...bytes));
			case 'base64url':
				return btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
			case 'hex': {
				let out = '';
				for (const b of bytes) out += HEX[b >> 4] + HEX[b & 15];
				return out;
			}
			case 'latin1':
			case 'binary':
			case 'ascii':
				return String.fromCharCode(...bytes);
			case 'utf16le':
			case 'utf-16le':
			case 'ucs2':
			case 'ucs-2': {
				let out = '';
				for (let i = 0; i + 1 < bytes.length; i += 2) out += String.fromCharCode(bytes[i] | (bytes[i + 1] << 8));
				return out;
			}
			default:
				throw new TypeError(`Unknown encoding: ${encoding}`);
		}
	}

	readUIntBE(offset, length) {
		let value = 0;
		for (let i = 0; i < length; i++) value = value * 256 + this[offset + i];
		return value;
	}

	readUIntLE(offset, length) {
		let value = 0;
		for (let i = length - 1; i >= 0; i--) value = value * 256 + this[offset + i];
		return value;
	}

	writeUIntBE(value, offset, length) {
		for (let i = length - 1; i >= 0; i--) {
			this[offset + i] = value & 0xff;
			value = Math.floor(value / 256);
		}
		return offset + length;
	}

	writeUIntLE(value, offset, length) {
		for (let i = 0; i < length; i++) {
			this[offset + i] = value & 0xff;
			value = Math.floor(value / 256);
		}
		return offset + length;
	}

	copy(target, target_start = 0, start = 0, end = this.length) {
		const bytes = this.subarray(start, Math.min(end, start + target.length - target_start));
		target.set(bytes, target_start);
		return bytes.length;
	}

	compare(other) {
		const n = Math.min(this.length, other.length);
		for (let i = 0; i < n; i++) {
			if (this[i] !== other[i]) return this[i] < other[i] ? -1 : 1;
		}
		return this.length === other.length ? 0 : this.length < other.length ? -1 : 1;
	}

	fill(value, start = 0, end = this.length, encoding) {
		if (typeof value === 'string') {
			const bytes = from_string(value, encoding);
			for (let i = start; i < end; i++) this[i] = bytes[(i - start) % bytes.length];
			return this;
		}
		return super.fill(value, start, end);
	}

	indexOf(value, offset = 0, encoding) {
		if (typeof value === 'number') return super.indexOf(value, offset);
		const needle = typeof value === 'string' ? from_string(value, encoding) : value;
		outer: for (let i = offset; i <= this.length - needle.length; i++) {
			for (let j = 0; j < needle.length; j++) if (this[i + j] !== needle[j]) continue outer;
			return i;
		}
		return -1;
	}

	includes(value, offset, encoding) {
		return this.indexOf(value, offset, encoding) !== -1;
	}

	static compare(a, b) {
		return Buffer.prototype.compare.call(a, b);
	}

	toJSON() {
		return { type: 'Buffer', data: [...this] };
	}

	equals(other) {
		return this.length === other.length && this.every((b, i) => b === other[i]);
	}

	subarray(start, end) {
		const s = super.subarray(start, end);
		return new Buffer(s.buffer, s.byteOffset, s.byteLength);
	}

	slice(start, end) {
		return this.subarray(start, end);
	}

	write(string, offset = 0, encoding = 'utf8') {
		const bytes = from_string(string, encoding);
		this.set(bytes.subarray(0, this.length - offset), offset);
		return Math.min(bytes.length, this.length - offset);
	}
}

for (const [name, method, size, little] of ACCESSORS) {
	Buffer.prototype[`read${name}`] = function (offset = 0) {
		return this.__view()[`get${method}`](offset, little);
	};
	Buffer.prototype[`write${name}`] = function (value, offset = 0) {
		this.__view()[`set${method}`](offset, value, little);
		return offset + size;
	};
	const lower = name.replace('UInt', 'Uint');
	if (lower !== name) {
		Buffer.prototype[`read${lower}`] = Buffer.prototype[`read${name}`];
		Buffer.prototype[`write${lower}`] = Buffer.prototype[`write${name}`];
	}
}
Object.defineProperty(Buffer.prototype, '__view', {
	value() {
		return new DataView(this.buffer, this.byteOffset, this.byteLength);
	}
});

export const Blob = globalThis.Blob;
export const File = globalThis.File;
export const atob = globalThis.atob;
export const btoa = globalThis.btoa;
export const kMaxLength = 2 ** 32;
export default { Buffer, Blob, File, atob, btoa, kMaxLength };
