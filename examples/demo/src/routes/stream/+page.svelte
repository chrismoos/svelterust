<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>Streaming</title></svelte:head>

<h1>{data.title}</h1>
<p>The title came with the page. The comments are a <code>Streamed</code> value that resolves later on the same response.</p>

{#await data.comments}
	<p data-testid="comments-pending">Loading comments…</p>
{:then comments}
	<ul data-testid="comments">
		{#each comments as c}<li><b>{c.author}</b>: {c.text}</li>{/each}
	</ul>
{/await}

{#await data.flaky}
	<p>Asking the flaky service…</p>
{:catch err}
	<p class="error" data-testid="flaky-error">{err.message}</p>
{/await}
