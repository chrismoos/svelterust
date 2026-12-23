<script lang="ts">
	import ferris from '#lib/ferris.svg?no-inline';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	let clicks = $state(0);
</script>

<svelte:head><title>SvelteRust</title></svelte:head>

<h1><img src={ferris} alt="" width="48" height="30" data-testid="logo" /> SvelteRust</h1>
<p data-testid="greeting">{data.greeting}</p>
<p>
	This page was rendered by Svelte running inside the Rust binary, then hydrated in your browser.
	The button below works because hydration attached the event handlers.
</p>
<button data-testid="counter" onclick={() => clicks++}>Clicked {clicks} times</button>

<div class="card">
	<h2>Rendered at</h2>
	<p data-testid="rendered-at">{data.rendered_at}</p>
</div>
