import { query } from '$app/server';
import { rust } from '#lib/rust.server.ts';

const TICK_MS = 100;
const TICKS = 3;

export const ticks = query.live(async function* () {
	for (let i = 1; i <= TICKS; i++) {
		await new Promise((resolve) => setTimeout(resolve, TICK_MS));
		yield await rust.greet(`tick ${i}`);
	}
});
