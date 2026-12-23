import { server_context } from '../server/context.js';

class ClientPage {
	url = $state.raw(new URL('http://localhost/'));
	params = $state.raw(/** @type {Record<string, string>} */ ({}));
	route = $state.raw(/** @type {{ id: string | null }} */ ({ id: null }));
	status = $state(200);
	error = $state.raw(/** @type {App.Error | null} */ (null));
	data = $state.raw(/** @type {Record<string, any>} */ ({}));
	form = $state.raw(/** @type {any} */ (null));
	state = $state.raw(/** @type {App.PageState} */ ({}));
}

class ClientNavigating {
	from = $state.raw(/** @type {import('../../../types/kit').NavigationTarget | null} */ (null));
	to = $state.raw(/** @type {import('../../../types/kit').NavigationTarget | null} */ (null));
	type = $state.raw(/** @type {import('../../../types/kit').NavigationType | null} */ (null));
	willUnload = $state.raw(/** @type {boolean | null} */ (null));
	delta = $state.raw(/** @type {number | null} */ (null));
	complete = $state.raw(/** @type {Promise<void> | null} */ (null));
}

class ClientUpdated {
	current = $state(false);
	/** @type {() => Promise<boolean>} */
	check = async () => false;
}

const server_page = {
	get url() {
		return server_context().page.url;
	},
	get params() {
		return server_context().page.params;
	},
	get route() {
		return server_context().page.route;
	},
	get status() {
		return server_context().page.status;
	},
	get error() {
		return server_context().page.error;
	},
	get data() {
		return server_context().page.data;
	},
	get form() {
		return server_context().page.form;
	},
	get state() {
		return {};
	}
};

const server_navigating = {
	from: null,
	to: null,
	type: null,
	willUnload: null,
	delta: null,
	complete: null
};

const server_updated = {
	current: false,
	check: async () => {
		throw new Error('updated.check() can only be called in the browser');
	}
};

export const client_page = /** @type {ClientPage} */ (import.meta.env.SSR ? null : new ClientPage());
export const client_navigating = /** @type {ClientNavigating} */ (import.meta.env.SSR ? null : new ClientNavigating());
export const client_updated = /** @type {ClientUpdated} */ (import.meta.env.SSR ? null : new ClientUpdated());

/** @type {ClientPage} */
export const page = import.meta.env.SSR ? /** @type {any} */ (server_page) : client_page;
/** @type {ClientNavigating} */
export const navigating = import.meta.env.SSR ? /** @type {any} */ (server_navigating) : client_navigating;
/** @type {ClientUpdated} */
export const updated = import.meta.env.SSR ? /** @type {any} */ (server_updated) : client_updated;
