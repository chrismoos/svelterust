<script lang="ts">
	let { data } = $props();
</script>

<h1>Streaming</h1>
<p class="now">Rendered at {data.now}</p>
{#await data.slow}
	<p class="pending">Waiting for Rust…</p>
{:then message}
	<p class="streamed">{message}</p>
{/await}
