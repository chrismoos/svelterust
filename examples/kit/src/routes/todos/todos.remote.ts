import { query } from '$app/server';
import { rust } from '#lib/rust.server.ts';

export const count = query(async () => {
	const todos = await rust.list_todos();
	return todos.filter((todo) => !todo.done).length;
});
