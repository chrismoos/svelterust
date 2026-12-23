<script lang="ts">
	let { children } = $props();
</script>

<div class="banner" data-testid="marketing-banner">Spring sale: everything is free, because it is a demo.</div>
{@render children()}

<style>
	.banner {
		background: var(--accent);
		color: white;
		padding: 0.5rem 1rem;
		border-radius: 0.5rem;
	}
</style>
