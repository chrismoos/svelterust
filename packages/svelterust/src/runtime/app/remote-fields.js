import { convert_form, deep_get, path_string, typed_name } from './form-data.js';

/**
 * Typed forms, the ones in `*.remote.ts`, use SvelteKit's field names, so the schema receives
 * numbers, booleans and nested objects.
 *
 * @typedef {{ path: (string | number)[], message: string }} Issue
 * @typedef {{
 *   input: () => Record<string, any>,
 *   issues: () => Issue[],
 *   set?: (name: string, value: any) => void,
 *   typed?: boolean,
 * }} FieldSource
 */

/** @param {(string | number)[]} path */
const path_name = (path) => path.map(String).join('.');

/** @param {FieldSource} source @param {string[]} path */
function field(source, path) {
	const name = source.typed ? path_string(path) : path.join('.');
	const own_issues = () => {
		const list = source.issues().filter((i) => (source.typed ? path_string(i.path) : path_name(i.path)) === name);
		return list.length ? list : undefined;
	};
	const target = {
		/**
		 * @param {string} type
		 * @param {string} [value] for checkboxes, radio buttons and submit buttons
		 */
		as(type, value) {
			const current = source.typed ? deep_get(source.input(), path) : source.input()[name];
			const is_array = source.typed && (type === 'select multiple' || (type === 'checkbox' && value !== undefined));
			/** @type {Record<string, any>} */
			const props = { name: source.typed ? typed_name(path, type === 'select multiple' ? 'select' : type, is_array) : name, type };
			if (type === 'select multiple') {
				delete props.type;
				props.multiple = true;
			}
			if (own_issues()) props['aria-invalid'] = 'true';
			if (type === 'checkbox') {
				props.value = value ?? 'on';
				props.checked = Array.isArray(current)
					? current.includes(props.value)
					: source.typed && value === undefined
						? current === true
						: current === props.value;
			} else if (type === 'radio') {
				props.value = value;
				props.checked = current === value;
			} else if (type === 'submit') {
				props.value = value;
			} else if (type !== 'file') {
				props.value = current ?? '';
			}
			return props;
		},
		value() {
			return source.typed ? deep_get(source.input(), path) : source.input()[name];
		},
		/** @param {any} value */
		set(value) {
			if (!source.set) throw new Error('Fields can only be set in the browser');
			source.set(name, value);
		},
		issues: own_issues
	};
	return new Proxy(target, {
		get(t, key) {
			if (key in t) return /** @type {any} */ (t)[key];
			if (typeof key === 'symbol') return undefined;
			return field(source, [...path, key]);
		}
	});
}

/** @param {FieldSource} source */
export function fields(source) {
	const root = {
		allIssues: () => {
			const list = source.issues();
			return list.length ? list : undefined;
		},
		issues: () => {
			const list = source.issues().filter((i) => i.path.length === 0);
			return list.length ? list : undefined;
		}
	};
	return new Proxy(root, {
		get(t, key) {
			if (key in t) return /** @type {any} */ (t)[key];
			if (typeof key === 'symbol') return undefined;
			return field(source, [key]);
		}
	});
}

/**
 * Fields that start with `_` are left out.
 *
 * @param {FormData} data
 * @param {boolean} [typed] converts SvelteKit's typed field names into the object they describe
 */
export function form_input(data, typed = false) {
	/** @type {Record<string, any>} */
	const input = {};
	for (const [name, value] of data) {
		if (name.startsWith('_') || typeof value !== 'string') continue;
		if (name in input) input[name] = [].concat(input[name], /** @type {any} */ (value));
		else input[name] = value;
	}
	return typed ? convert_form(input) : input;
}

/**
 * @param {any} schema
 * @param {Record<string, any>} value
 * @returns {Promise<Issue[]>}
 */
export async function run_schema(schema, value) {
	const result = await schema['~standard'].validate(value);
	if (!result.issues) return [];
	return result.issues.map((/** @type {any} */ i) => ({
		message: i.message,
		path: (i.path ?? []).map((/** @type {any} */ p) => (typeof p === 'object' ? p.key : p))
	}));
}
