import type { Adapter } from '@sveltejs/kit';

/** Builds a SvelteKit app that a Rust binary embeds. `out` is `build` by default. */
export default function adapter(options?: { out?: string }): Adapter;
