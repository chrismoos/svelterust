import { applyAction, invalidateAll } from '../client/client.js';
import { native_fetch } from '../client/fetcher.js';
import { decode } from '../transport.js';

export { applyAction };

/** @param {string} text */
export function deserialize(text) {
	const result = JSON.parse(text);
	if ('data' in result) result.data = decode(result.data);
	if (result.type === 'error' && result.error && typeof result.error === 'object' && !('message' in result.error)) {
		result.error = { message: 'Internal Error', ...result.error };
	}
	return result;
}

/** @param {HTMLFormElement} form */
function clone_form(form) {
	return /** @type {HTMLFormElement} */ (HTMLFormElement.prototype.cloneNode.call(form));
}

/**
 * @param {HTMLFormElement} form_element
 * @param {(input: any) => any} [submit]
 */
export function enhance(form_element, submit = () => {}) {
	/**
	 * @param {{ action: URL, result: any, reset?: boolean, invalidateAll?: boolean }} opts
	 */
	const fallback_callback = async ({ action, result, reset = true, invalidateAll: should_invalidate = true }) => {
		if (result.type === 'success') {
			if (reset) HTMLFormElement.prototype.reset.call(form_element);
			if (should_invalidate) await invalidateAll();
		}
		if (location.origin + location.pathname === action.origin + action.pathname || result.type === 'redirect' || result.type === 'error') {
			await applyAction(result);
		}
	};

	/** @param {SubmitEvent} event */
	async function handle_submit(event) {
		const method = event.submitter?.hasAttribute('formmethod')
			? /** @type {HTMLButtonElement | HTMLInputElement} */ (event.submitter).formMethod
			: clone_form(form_element).method;
		if (method !== 'post') return;
		event.preventDefault();

		const action = new URL(
			event.submitter?.hasAttribute('formaction')
				? /** @type {HTMLButtonElement | HTMLInputElement} */ (event.submitter).formAction
				: clone_form(form_element).action
		);
		const enctype = event.submitter?.hasAttribute('formenctype')
			? /** @type {HTMLButtonElement | HTMLInputElement} */ (event.submitter).formEnctype
			: clone_form(form_element).enctype;
		const form_data = new FormData(form_element, /** @type {any} */ (event.submitter));

		const controller = new AbortController();
		let cancelled = false;
		const callback =
			(await submit({
				action,
				cancel: () => (cancelled = true),
				controller,
				formData: form_data,
				formElement: form_element,
				submitter: event.submitter
			})) ?? fallback_callback;
		if (cancelled) return;

		/** @type {any} */
		let result;
		try {
			const headers = new Headers({
				accept: 'application/json',
				'x-sveltekit-action': 'true'
			});
			if (enctype !== 'multipart/form-data') {
				headers.set(
					'content-type',
					/^(:?application\/x-www-form-urlencoded|text\/plain)$/.test(enctype)
						? enctype
						: 'application/x-www-form-urlencoded'
				);
			}
			const body =
				enctype === 'multipart/form-data' ? form_data : new URLSearchParams(/** @type {any} */ (form_data));
			const response = await native_fetch(action, {
				method: 'POST',
				headers,
				cache: 'no-store',
				body,
				signal: controller.signal
			});
			result = deserialize(await response.text());
			if (result.type === 'error') result.status = response.status;
		} catch (error) {
			if (/** @type {any} */ (error)?.name === 'AbortError') return;
			result = { type: 'error', error };
		}

		await callback({
			action,
			formData: form_data,
			formElement: form_element,
			update: (/** @type {any} */ opts) =>
				fallback_callback({ action, result, reset: opts?.reset, invalidateAll: opts?.invalidateAll }),
			result
		});
	}

	HTMLFormElement.prototype.addEventListener.call(form_element, 'submit', /** @type {any} */ (handle_submit));
	return {
		destroy() {
			HTMLFormElement.prototype.removeEventListener.call(form_element, 'submit', /** @type {any} */ (handle_submit));
		}
	};
}

