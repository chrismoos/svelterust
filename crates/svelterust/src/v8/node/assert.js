export class AssertionError extends Error {
	constructor(message) {
		super(message);
		this.name = 'AssertionError';
		this.code = 'ERR_ASSERTION';
	}
}

function check(condition, message, fallback) {
	if (!condition) throw message instanceof Error ? message : new AssertionError(message ?? fallback);
}

function deep_equal(a, b) {
	if (Object.is(a, b)) return true;
	if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
	if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(b)) return false;
	const keys = Object.keys(a);
	if (keys.length !== Object.keys(b).length) return false;
	return keys.every((k) => deep_equal(a[k], b[k]));
}

export default function assert(value, message) {
	check(value, message, 'The expression evaluated to a falsy value');
}
export const ok = assert;
export const equal = (a, b, m) => check(a == b, m, `${a} == ${b}`);
export const notEqual = (a, b, m) => check(a != b, m, `${a} != ${b}`);
export const strictEqual = (a, b, m) => check(Object.is(a, b), m, `Expected values to be strictly equal: ${a} !== ${b}`);
export const notStrictEqual = (a, b, m) => check(!Object.is(a, b), m, `Expected values to differ: ${a}`);
export const deepStrictEqual = (a, b, m) => check(deep_equal(a, b), m, 'Expected values to be deeply equal');
export const deepEqual = deepStrictEqual;
export const fail = (m) => check(false, m, 'Failed');
export function throws(fn, _expected, m) {
	try {
		fn();
	} catch {
		return;
	}
	check(false, m, 'Missing expected exception');
}
assert.ok = ok;
assert.equal = equal;
assert.strictEqual = strictEqual;
assert.deepStrictEqual = deepStrictEqual;
assert.fail = fail;
assert.throws = throws;
assert.AssertionError = AssertionError;
