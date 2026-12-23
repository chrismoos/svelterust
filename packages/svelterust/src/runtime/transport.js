/** Must match `TRANSPORT_KEY` in the `svelterust` crate. */
const TRANSPORT_KEY = '__svelterust_transport';

/** @type {Record<string, { encode?: (value: any) => any, decode: (value: any) => any }>} */
let decoders = {};

/** @param {Record<string, any> | undefined} transport */
export function set_transport(transport) {
	decoders = transport ?? {};
}

/**
 * @param {any} value
 * @returns {any}
 */
export function decode(value) {
	if (Array.isArray(value)) return value.map(decode);
	if (value && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype) {
		if (typeof value[TRANSPORT_KEY] === 'string' && 'value' in value && Object.keys(value).length === 2) {
			const decoder = decoders[value[TRANSPORT_KEY]];
			if (!decoder) throw new Error(`No transport named "${value[TRANSPORT_KEY]}" in src/hooks.ts`);
			return decoder.decode(decode(value.value));
		}
		/** @type {Record<string, any>} */
		const out = {};
		for (const k of Object.keys(value)) out[k] = decode(value[k]);
		return out;
	}
	return value;
}

/**
 * @param {any} value
 * @returns {any}
 */
export function encode(value) {
	for (const [name, transport] of Object.entries(decoders)) {
		const encoded = transport.encode?.(value);
		if (encoded) return { [TRANSPORT_KEY]: name, value: encode(encoded) };
	}
	if (Array.isArray(value)) return value.map(encode);
	if (value && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype) {
		/** @type {Record<string, any>} */
		const out = {};
		for (const k of Object.keys(value)) out[k] = encode(value[k]);
		return out;
	}
	return value;
}
