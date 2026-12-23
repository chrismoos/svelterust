<script lang="ts">
	import { base } from '$app/paths';

	type Time = { now: number; from_ssr: boolean };

	const time: Time = await fetch(`${base}/api/time`).then((r) => r.json());
	let count = $state(1);
	const doubled = $derived(await Promise.resolve(count * 2));
</script>

<svelte:head><title>Async components</title></svelte:head>

<h1>Async components</h1>
<p>
	This component awaits in its script, using Svelte's experimental async mode. The server waits for the
	<code>fetch</code> before sending the HTML.
</p>
<p>Fetched during server rendering: <span data-testid="async-ssr">{time.from_ssr}</span></p>
<p><button data-testid="async-count" onclick={() => count++}>{count} doubled is {doubled}</button></p>
