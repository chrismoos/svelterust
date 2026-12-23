/**
 * SvelteKit's field names: `n:` marks a number, `b:` a boolean, a trailing `[]` an array, and dots
 * and brackets a nested path.
 */

const NUMBER_PREFIX = 'n:';
const BOOLEAN_PREFIX = 'b:';
const ARRAY_SUFFIX = '[]';
const FORBIDDEN_KEYS = new Set(['__proto__', 'constructor', 'prototype']);
/**
 * Limits empty array slots, because one field like `a[400000000]` would allocate all of them.
 */
const MAX_ARRAY_GAPS = 100_000;
const PATH_PATTERN = /^[a-zA-Z_$]\w*(\.[a-zA-Z_$]\w*|\[\d+\])*$/;

/**
 * @param {(string | number)[]} path
 * @param {string} type
 * @param {boolean} is_array
 */
export function typed_name(path, type, is_array) {
	let prefix = '';
	if (type === 'number' || type === 'range') prefix = NUMBER_PREFIX;
	else if (type === 'checkbox' && !is_array) prefix = BOOLEAN_PREFIX;
	return prefix + path_string(path) + (is_array ? ARRAY_SUFFIX : '');
}

/**
 * `['user', 'tags', 0]` becomes `user.tags[0]`.
 *
 * @param {(string | number)[]} path
 */
export function path_string(path) {
	let out = '';
	for (const part of path) {
		if (typeof part === 'number' || /^\d+$/.test(String(part))) out += `[${part}]`;
		else out += out ? `.${part}` : String(part);
	}
	return out;
}

/** @param {string} name */
function parse_key(name) {
	/** @type {'number' | 'boolean' | null} */
	let type = null;
	if (name.startsWith(NUMBER_PREFIX)) {
		type = 'number';
		name = name.slice(NUMBER_PREFIX.length);
	} else if (name.startsWith(BOOLEAN_PREFIX)) {
		type = 'boolean';
		name = name.slice(BOOLEAN_PREFIX.length);
	}
	const is_array = name.endsWith(ARRAY_SUFFIX);
	if (is_array) name = name.slice(0, -ARRAY_SUFFIX.length);
	return { name, type, is_array };
}

/** @param {'number' | 'boolean' | null} type @param {any} value @returns {any} */
function coerce(type, value) {
	if (Array.isArray(value)) return value.map((v) => coerce(type, v));
	if (type === 'number') return value === '' ? undefined : parseFloat(value);
	if (type === 'boolean') return value === 'on';
	return value;
}

/**
 * @param {Record<string, any>} object
 * @param {string[]} keys
 * @param {any} value
 * @param {{ gaps: number }} [budget] array slots that may still be left empty
 */
function deep_set(object, keys, value, budget) {
	/** @param {any} target @param {string} key */
	const claim = (target, key) => {
		if (!budget || !Array.isArray(target)) return;
		budget.gaps -= Math.max(0, Number(key) - target.length);
		if (budget.gaps < 0) throw new Error(`Form field array index ${key} is too large`);
	};
	let current = object;
	for (let i = 0; i < keys.length - 1; i++) {
		const key = keys[i];
		if (FORBIDDEN_KEYS.has(key)) throw new Error(`Invalid form field name: ${key}`);
		const is_array = /^\d+$/.test(keys[i + 1]);
		const inner = Object.hasOwn(current, key) ? current[key] : undefined;
		if (inner != null && is_array !== Array.isArray(inner)) {
			throw new Error(`Form field ${keys[i + 1]} is used both as an array index and an object key`);
		}
		claim(current, key);
		if (inner == null) current[key] = is_array ? [] : {};
		current = current[key];
	}
	const last = keys[keys.length - 1];
	if (FORBIDDEN_KEYS.has(last)) throw new Error(`Invalid form field name: ${last}`);
	claim(current, last);
	current[last] = value;
}

/**
 * Names that start with `_` are skipped, as in SvelteKit.
 *
 * @param {Record<string, string | string[]>} fields
 */
export function convert_form(fields) {
	/** @type {Record<string, any>} */
	const out = {};
	const budget = { gaps: MAX_ARRAY_GAPS };
	for (const [raw, value] of Object.entries(fields)) {
		if (raw.startsWith('_')) continue;
		const field = parse_key(raw);
		if (!PATH_PATTERN.test(field.name)) throw new Error(`Invalid form field name: ${field.name}`);
		const values = Array.isArray(value) ? value : [value];
		if (values.length > 1 && !field.is_array) {
			throw new Error(`Form field ${field.name} was submitted ${values.length} times`);
		}
		deep_set(out, field.name.split(/\.|\[|\]/).filter(Boolean), coerce(field.type, field.is_array ? values : values[0]), budget);
	}
	return out;
}

/** @param {Record<string, any>} object @param {(string | number)[]} path */
export function deep_get(object, path) {
	let current = object;
	for (const key of path) {
		if (current == null || typeof current !== 'object') return undefined;
		current = current[key];
	}
	return current;
}

/**
 * @param {Record<string, any>} object
 * @param {string} name
 * @param {any} value
 */
export function with_value(object, name, value) {
	const copy = structuredClone(object);
	deep_set(copy, name.split(/\.|\[|\]/).filter(Boolean), value);
	return copy;
}
