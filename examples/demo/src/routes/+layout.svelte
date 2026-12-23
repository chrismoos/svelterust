<script lang="ts">
	import '../app.css';
	import Nav from '#lib/components/Nav.svelte';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();
	let visits = $state(0);
</script>

<Nav />
<main>
	<p class="who" data-testid="user">{data.user ? `Signed in as ${data.user.name}` : 'Not signed in'}</p>
	{@render children()}
</main>
<footer>
	<button data-testid="layout-counter" onclick={() => visits++}>Layout state: {visits}</button>
</footer>

<style>
	footer {
		max-width: 52rem;
		margin: 0 auto;
		padding: 0 1rem 2rem;
	}
	.who {
		color: var(--muted);
		font-size: 0.875rem;
		margin: 0;
	}
</style>
