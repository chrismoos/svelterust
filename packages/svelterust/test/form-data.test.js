import { describe, expect, test } from 'vitest';
import { convert_form, path_string, typed_name, with_value } from '../src/runtime/app/form-data.js';

describe('typed form fields', () => {
	test('names say how to convert each value, as SvelteKit names them', () => {
		expect(typed_name(['age'], 'number', false)).toBe('n:age');
		expect(typed_name(['volume'], 'range', false)).toBe('n:volume');
		expect(typed_name(['agree'], 'checkbox', false)).toBe('b:agree');
		expect(typed_name(['tags'], 'checkbox', true)).toBe('tags[]');
		expect(typed_name(['user', 'name'], 'text', false)).toBe('user.name');
		expect(typed_name(['items', '0', 'title'], 'text', false)).toBe('items[0].title');
	});

	test('paths join with dots and brackets', () => {
		expect(path_string(['a', 'b', 2, 'c'])).toBe('a.b[2].c');
	});

	test('submitted fields become the typed, nested object a schema checks', () => {
		expect(
			convert_form({
				'user.name': 'Ada',
				'n:user.age': '36',
				'b:agree': 'on',
				'tags[]': ['work', 'home'],
				'items[0].title': 'first',
				'items[1].title': 'second',
				'n:empty': '',
				_secret: 'skipped'
			})
		).toEqual({
			user: { name: 'Ada', age: 36 },
			agree: true,
			tags: ['work', 'home'],
			items: [{ title: 'first' }, { title: 'second' }],
			empty: undefined
		});
	});

	test('a single value of an array field is still an array', () => {
		expect(convert_form({ 'tags[]': 'only' })).toEqual({ tags: ['only'] });
	});

	test('repeated values need an array name', () => {
		expect(() => convert_form({ name: ['a', 'b'] })).toThrow(/submitted 2 times/);
	});

	test('names that would reach the prototype never do', () => {
		expect(convert_form({ '__proto__.polluted': 'yes' })).toEqual({});
		expect(() => convert_form({ 'a.__proto__.polluted': 'yes' })).toThrow(/Invalid form field name/);
		expect(() => convert_form({ 'a.constructor': 'yes' })).toThrow(/Invalid form field name/);
		expect(/** @type {any} */ ({}).polluted).toBeUndefined();
	});

	test('a path used both as an array and an object is an error', () => {
		expect(() => convert_form({ 'a[0]': 'x', 'a.b': 'y' })).toThrow(/both as an array index and an object key/);
	});

	test('an array index far past the submitted items is an error', () => {
		expect(() => convert_form({ 'a[400000000]': 'x' })).toThrow(/too large/);
		expect(() => convert_form({ 'a[400000000].b': 'x' })).toThrow(/too large/);
		expect(() => convert_form({ 'a[0][400000000]': 'x' })).toThrow(/too large/);
		expect(() => convert_form({ 'a[60000]': 'x', 'b[60000]': 'x' })).toThrow(/too large/);
	});

	test('array items may arrive in any order and leave gaps', () => {
		expect(convert_form({ 'a[10]': 'k', 'a[2]': 'c' }).a).toHaveLength(11);
		const rows = Array.from({ length: 20_000 }, (_, i) => `a[${i}]`).sort();
		expect(convert_form(Object.fromEntries(rows.map((name) => [name, 'x']))).a).toHaveLength(20_000);
	});

	test('setting a value by path copies the input', () => {
		const input = { user: { name: 'Ada' } };
		const out = with_value(input, 'user.name', 'Grace');
		expect(out).toEqual({ user: { name: 'Grace' } });
		expect(input.user.name).toBe('Ada');
	});
});
