import { error } from '@sveltejs/kit';

export function load() {
	error(400, 'The universal load refused');
}
