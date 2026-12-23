<script lang="ts">
	import { invalidate } from '$app/navigation';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>Universal load</title></svelte:head>

<h1>Universal load</h1>
<p>
	<code>+page.ts</code> runs in QuickJS during server rendering and in the browser afterwards. Its <code>fetch</code>
	reaches the Rust endpoint in-process on the server, and the response is inlined into the page so hydration does not
	fetch it again.
</p>
<div class="card">
	<p>Server time: <span data-testid="now">{data.time.now}</span></p>
	<p>Fetched during server rendering: <span data-testid="from-ssr">{data.time.from_ssr}</span></p>
	<p>Last loaded in: <span data-testid="loaded-in">{data.loaded_in}</span></p>
	<p>The API saw you as: <span data-testid="who">{data.who.name ?? 'nobody'}</span></p>
</div>
<button data-testid="invalidate" onclick={() => invalidate('app:time')}>Load again</button>
