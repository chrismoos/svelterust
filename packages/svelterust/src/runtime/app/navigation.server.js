/** @param {string} name */
function guard(name) {
	return () => {
		throw new Error(`Cannot call ${name}(...) on the server`);
	};
}

export const goto = guard('goto');
export const invalidate = guard('invalidate');
export const invalidateAll = guard('invalidateAll');
export const refreshAll = guard('refreshAll');
export const preloadData = guard('preloadData');
export const preloadCode = guard('preloadCode');
export const pushState = guard('pushState');
export const replaceState = guard('replaceState');
export const disableScrollHandling = guard('disableScrollHandling');
export const beforeNavigate = () => {};
export const onNavigate = () => {};
export const afterNavigate = () => {};
