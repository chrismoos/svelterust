import { onMount } from 'svelte';
import {
	after_navigate_callbacks,
	before_navigate_callbacks,
	on_navigate_callbacks
} from '../client/client.js';

export {
	disableScrollHandling,
	goto,
	invalidate,
	invalidateAll,
	preloadCode,
	preloadData,
	pushState,
	refreshAll,
	replaceState
} from '../client/client.js';

/** @param {Set<Function>} set @param {Function} fn */
function lifecycle(set, fn) {
	onMount(() => {
		set.add(fn);
		return () => set.delete(fn);
	});
}

/** @param {(nav: any) => void} fn */
export function beforeNavigate(fn) {
	lifecycle(before_navigate_callbacks, fn);
}

/** @param {(nav: any) => any} fn */
export function onNavigate(fn) {
	lifecycle(on_navigate_callbacks, fn);
}

/** @param {(nav: any) => void} fn */
export function afterNavigate(fn) {
	lifecycle(after_navigate_callbacks, fn);
}
