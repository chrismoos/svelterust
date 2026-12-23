<script lang="ts">
	import { page, navigating } from '$app/state';
	import { resolve } from '$app/paths';

	const links: [Parameters<typeof resolve>[0], string][] = [
		['/', 'Home'],
		['/todos', 'Todos'],
		['/blog', 'Blog'],
		['/universal', 'Universal load'],
		['/account', 'Account'],
		['/navigation', 'Navigation'],
		['/features', 'More']
	];
</script>

<nav>
	{#each links as [href, label]}
		<a href={resolve(href)} aria-current={page.url.pathname === resolve(href) ? 'page' : undefined}>{label}</a>
	{/each}
	<span class="status" data-testid="navigating">{navigating.to ? `loading ${navigating.to.url.pathname}` : 'idle'}</span>
</nav>

<style>
	nav {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem 1rem;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--border);
		background: var(--card);
	}
	a {
		text-decoration: none;
	}
	a[aria-current='page'] {
		font-weight: 700;
		text-decoration: underline;
	}
	.status {
		margin-left: auto;
		color: var(--muted);
		font-size: 0.875rem;
	}
</style>
