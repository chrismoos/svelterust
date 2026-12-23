import { fail } from '@sveltejs/kit';
import { rust } from '#lib/rust.server.ts';
import type { Actions, PageServerLoad } from './$types';

export const load: PageServerLoad = async () => {
	return { todos: await rust.list_todos() };
};

export const actions: Actions = {
	add: async ({ request }) => {
		const text = String((await request.formData()).get('text') ?? '').trim();
		if (!text) return fail(400, { missing: true });
		await rust.add_todo(text);
	},
	toggle: async ({ request }) => {
		const id = Number((await request.formData()).get('id'));
		await rust.toggle_todo(id);
	}
};
