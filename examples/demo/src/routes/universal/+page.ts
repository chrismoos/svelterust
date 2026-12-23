import { base } from '$app/paths';
import type { PageLoad } from './$types';

type TimeResponse = { now: number; from_ssr: boolean };

export const load = (async ({ fetch, depends, setHeaders }) => {
	depends('app:time');
	setHeaders({ 'cache-control': 'private, max-age=0' });
	const [time, who]: [TimeResponse, { name: string | null }] = await Promise.all([
		fetch(`${base}/api/time`).then((r) => r.json()),
		fetch(`${base}/api/whoami`).then((r) => r.json())
	]);
	return { time, who, loaded_in: typeof window === 'undefined' ? 'server' : 'browser' };
}) satisfies PageLoad;
