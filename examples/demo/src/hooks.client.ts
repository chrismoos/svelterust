import type { HandleClientError } from '@sveltejs/kit';

export const handleError: HandleClientError = ({ error, status }) => {
	console.error('client error', status, error);
	return { message: 'Something went wrong in the browser', id: 'client' };
};
