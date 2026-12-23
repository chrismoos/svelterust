import { describe, expect, test } from 'vitest';
import { decode, encode, set_transport } from '../src/runtime/transport.js';

class Point {
	/** @param {number} x @param {number} y */
	constructor(x, y) {
		this.x = x;
		this.y = y;
	}
}

describe('transport decode', () => {
	test('decodes encoded values anywhere, including nested ones', () => {
		set_transport({ Point: { decode: (/** @type {any} */ v) => new Point(v.x, v.y) } });
		const out = decode({ a: { __svelterust_transport: 'Point', value: { x: 1, y: 2 } }, list: [{ __svelterust_transport: 'Point', value: { x: 3, y: 4 } }], plain: { value: 1 } });
		expect(out.a).toBeInstanceOf(Point);
		expect(out.list[0].y).toBe(4);
		expect(out.plain).toEqual({ value: 1 });
	});

	test('an unknown transport name is an error, not silently raw data', () => {
		set_transport({});
		expect(() => decode({ __svelterust_transport: 'Missing', value: 1 })).toThrow(/No transport named "Missing"/);
	});
});

describe('transport encode', () => {
	test('encodes what a transport accepts so decode restores it', () => {
		const transport = {
			Point: {
				encode: (/** @type {any} */ v) => v instanceof Point && { x: v.x, y: v.y },
				decode: (/** @type {any} */ v) => new Point(v.x, v.y)
			}
		};
		set_transport(transport);
		const encoded = encode({ at: new Point(1, 2), list: [new Point(3, 4)], plain: { n: 1 } });
		expect(encoded.at).toEqual({ __svelterust_transport: 'Point', value: { x: 1, y: 2 } });
		expect(encoded.plain).toEqual({ n: 1 });
		const decoded = decode(JSON.parse(JSON.stringify(encoded)));
		expect(decoded.list[0]).toBeInstanceOf(Point);
		expect(decoded.list[0].x).toBe(3);
	});
});
