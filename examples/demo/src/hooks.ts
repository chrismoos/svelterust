import type { Reroute } from '@sveltejs/kit';
import { Vector } from '#lib/vector';

const translated: Record<string, string> = {
	'/de/ueber-uns': '/about',
	'/fr/a-propos': '/about'
};

export const reroute: Reroute = ({ url }) => translated[url.pathname];

export const transport = {
	Vector: {
		encode: (value: unknown) => value instanceof Vector && { x: value.x, y: value.y },
		decode: ({ x, y }: { x: number; y: number }) => new Vector(x, y)
	}
};
