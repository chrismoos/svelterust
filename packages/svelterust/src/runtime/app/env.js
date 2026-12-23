export const browser = !import.meta.env.SSR;
export const dev = !!import.meta.env.DEV;
/** True while `cargo run -- prerender` runs. */
export const building = import.meta.env.SSR ? !!(/** @type {any} */ (globalThis).__svelterust_building) : false;
export const version = __SVELTERUST_VERSION__;
