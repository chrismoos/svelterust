export type StaticAdapter = { name: 'static'; pages: string; fallback: string | null };

/**
 * Builds a static site, like `@sveltejs/adapter-static`. Every page must be prerenderable unless
 * `fallback` is set.
 */
export default function adapter(options?: { pages?: string; fallback?: string }): StaticAdapter;
