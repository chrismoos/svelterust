// The options must be known without running the module, because a server may not have a JavaScript
// engine.

const OPTIONS = ['ssr', 'csr', 'prerender', 'trailingSlash'];

/**
 * Keeps every offset.
 *
 * @param {string} source
 */
function blank(source) {
	let out = '';
	let i = 0;
	while (i < source.length) {
		const c = source[i];
		const next = source[i + 1];
		if (c === '/' && next === '/') {
			const end = source.indexOf('\n', i);
			const stop = end === -1 ? source.length : end;
			out += ' '.repeat(stop - i);
			i = stop;
		} else if (c === '/' && next === '*') {
			const end = source.indexOf('*/', i + 2);
			const stop = end === -1 ? source.length : end + 2;
			out += source.slice(i, stop).replace(/[^\n]/g, ' ');
			i = stop;
		} else if (c === '"' || c === "'" || c === '`') {
			let j = i + 1;
			while (j < source.length && source[j] !== c) j += source[j] === '\\' ? 2 : 1;
			const stop = Math.min(j + 1, source.length);
			out += c + source.slice(i + 1, stop - 1).replace(/[^\n]/g, ' ') + (stop - 1 > i ? c : '');
			i = stop;
		} else {
			out += c;
			i += 1;
		}
	}
	return out;
}

/**
 * `dynamic` is set when only running the module can resolve an option.
 *
 * @param {string} source
 * @returns {{ options: Record<string, boolean | string>, dynamic: boolean }}
 */
export function static_page_options(source) {
	const code = blank(source);
	/** @type {Record<string, boolean | string>} */
	const options = {};
	let dynamic = /\bexport\s*\*/.test(code);

	for (const match of code.matchAll(/\bexport\s+(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*/g)) {
		const name = match[1];
		const at = match.index + match[0].length;
		if (name === 'load' || name === 'entries') {
			options[name] = true;
			continue;
		}
		if (!OPTIONS.includes(name)) continue;
		const literal = /^(true|false|(['"])[^'"\n]*\2)\s*(?:as\s+const\s*)?(?:;|\r?\n|$)/.exec(code.slice(at));
		if (!literal) {
			dynamic = true;
		} else if (literal[2]) {
			options[name] = source.slice(at + 1, at + literal[1].length - 1);
		} else {
			options[name] = literal[1] === 'true';
		}
	}
	for (const match of code.matchAll(/\bexport\s+(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)/g)) {
		if (match[1] === 'load' || match[1] === 'entries') options[match[1]] = true;
	}
	for (const match of code.matchAll(/\bexport\s*\{([^}]*)\}/g)) {
		for (const item of match[1].split(',')) {
			const name = item.trim().split(/\s+as\s+/).pop()?.trim() ?? '';
			if (name === 'load' || name === 'entries') options[name] = true;
			else if (OPTIONS.includes(name)) dynamic = true;
		}
	}
	return { options, dynamic };
}
