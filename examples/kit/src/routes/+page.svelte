<script lang="ts">
	let { data } = $props();
</script>

<h1>{data.greeting}</h1>
<p>This page was rendered by SvelteKit inside a Rust binary, with a greeting from Rust.</p>
