<script lang="ts">
	import { building } from '$app/env';
	import { page } from '$app/state';
</script>

<svelte:head><title>About</title></svelte:head>

<h1 data-testid="about">About</h1>
<p>Rendered once and then served from memory: <code>export const prerender = true</code> in <code>+page.ts</code>.</p>
<p>Rendered by <code data-testid="building">{building ? 'cargo run -- prerender' : 'the running server'}</code>.</p>
<p>You asked for <code data-testid="about-url">{page.url.pathname}</code>.</p>
