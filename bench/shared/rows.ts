/** Must match the rows in bench/native/src/routes/data/+page.server.rs. */
export type Row = { id: number; name: string; email: string; score: number; tags: string[] };

const SCORE_MODULUS = 1000;
const SCORE_STEP = 7919;
const TAG_GROUPS = [5, 7];

export function rows(count: number): Row[] {
	return Array.from({ length: count }, (_, i) => ({
		id: i,
		name: `User ${i}`,
		email: `user${i}@example.com`,
		score: (i * SCORE_STEP) % SCORE_MODULUS,
		tags: TAG_GROUPS.map((g) => `t${i % g}`)
	}));
}
