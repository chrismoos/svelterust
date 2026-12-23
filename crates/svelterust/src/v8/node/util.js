// The adapter's stand-in adds the rest.
export const format = (...args) => globalThis.__svelterust_format(args);
export function inherits(ctor, superCtor) {
	Object.setPrototypeOf(ctor.prototype, superCtor.prototype);
	Object.setPrototypeOf(ctor, superCtor);
	ctor.super_ = superCtor;
}
export const TextEncoder = globalThis.TextEncoder;
export const TextDecoder = globalThis.TextDecoder;
export default { format, inherits, TextEncoder, TextDecoder };
