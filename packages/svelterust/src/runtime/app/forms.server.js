export function enhance() {
	return { destroy() {} };
}

export function applyAction() {
	throw new Error('Cannot call applyAction(...) on the server');
}

/** @param {string} text */
export function deserialize(text) {
	return JSON.parse(text);
}
