/** @param {string} what */
export function unavailable(what) {
	return new Error(`${what} is not available in the svelterust engine. Call a Rust function instead.`);
}
