/**
 * Builds a static site, like `@sveltejs/adapter-static`. Every page must be prerenderable unless
 * `fallback` is set.
 *
 * @param {{ pages?: string, fallback?: string }} [options]
 */
export default function adapter({ pages = 'build-static', fallback } = {}) {
	return { name: 'static', pages, fallback: fallback ?? null };
}
