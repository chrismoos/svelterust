// UTF-8 only.
export class StringDecoder {
	#decoder;
	constructor(encoding = 'utf8') {
		if (!['utf8', 'utf-8'].includes(String(encoding).toLowerCase())) {
			throw new TypeError(`Unsupported encoding: ${encoding}`);
		}
		this.#decoder = new TextDecoder();
	}
	write(bytes) {
		return this.#decoder.decode(bytes, { stream: true });
	}
	end(bytes) {
		return (bytes ? this.write(bytes) : '') + this.#decoder.decode();
	}
}
export default { StringDecoder };
