<script lang="ts">
	let { children } = $props();
</script>

<nav>
	<a href="/">Home</a>
	<a href="/todos">Todos</a>
	<a href="/remote">Remote</a>
	<a href="/stream">Streaming</a>
	<a href="/" data-sveltekit-reload>Home (full reload)</a>
</nav>

<main>
	{@render children()}
</main>
