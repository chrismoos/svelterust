import { rust } from '#lib/rust.server.ts';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async () => {
	return { greeting: await rust.greet('SvelteKit') };
};
