import { command, form, query } from '$app/server';
import * as v from 'valibot';
import { rust } from '#lib/rust.server.ts';

const MAX_TEXT = 60;

export const todos = query(() => rust.list_todos());

export const addTodo = form(
	v.object({
		text: v.pipe(
			v.string(),
			v.trim(),
			v.minLength(1, 'Write something first.'),
			v.maxLength(MAX_TEXT, `Keep it under ${MAX_TEXT} characters.`)
		)
	}),
	async ({ text }) => {
		const todo = await rust.add_todo(text);
		await todos().refresh();
		return todo;
	}
);

export const toggleTodo = command(v.number(), async (id) => {
	await rust.toggle_todo(id);
	await todos().refresh();
});
