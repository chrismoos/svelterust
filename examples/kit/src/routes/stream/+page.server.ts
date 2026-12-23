import { rust } from '#lib/rust.server.ts';
import type { PageServerLoad } from './$types';

const STREAM_DELAY_MS = 300;

export const load: PageServerLoad = () => {
	return {
		now: new Date().toISOString(),
		slow: new Promise((resolve) => setTimeout(resolve, STREAM_DELAY_MS)).then(() =>
			rust.greet('a streamed promise')
		)
	};
};
