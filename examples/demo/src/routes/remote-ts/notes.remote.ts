import { command, form, getRequestEvent, prerender, query } from '$app/server';
import { invalid } from '@sveltejs/kit';
import * as v from 'valibot';
import { rust } from '#lib/rust.server';

const MAX_TEXT = 60;
const MAX_PRIORITY = 5;
const VISITS_COOKIE = 'remote_ts_visits';

export const notes = query(() => rust.notes());

export const noteText = query.batch(v.number(), async (ids) => {
	const all = await rust.notes();
	return (id) => all.find((n) => n.id === id)?.text ?? null;
});

export const limits = prerender(() => ({ maxText: MAX_TEXT, maxPriority: MAX_PRIORITY }));

export const addNote = form(
	v.object({
		text: v.pipe(
			v.string(),
			v.trim(),
			v.minLength(1, 'Write something first.'),
			v.maxLength(MAX_TEXT, `Keep it under ${MAX_TEXT} characters.`)
		),
		priority: v.pipe(v.number('Pick a priority.'), v.integer(), v.minValue(1), v.maxValue(MAX_PRIORITY)),
		pinned: v.optional(v.boolean(), false),
		tags: v.optional(v.array(v.string()), [])
	}),
	async (data, issue) => {
		if (data.text.toLowerCase() === 'spam') invalid(issue.text('That looks like spam.'));
		const note = await rust.add_note(data);
		await notes().refresh();
		return note;
	}
);

export const toggleNote = command(v.number(), async (id) => {
	const note = await rust.toggle_note(id);
	await notes().refresh();
	return note;
});

export const visits = query(() => Number(getRequestEvent().cookies.get(VISITS_COOKIE) ?? 0));

export const visit = command(async () => {
	const { cookies } = getRequestEvent();
	const count = Number(cookies.get(VISITS_COOKIE) ?? 0) + 1;
	cookies.set(VISITS_COOKIE, String(count), { path: '/' });
	await visits().refresh();
	return count;
});
