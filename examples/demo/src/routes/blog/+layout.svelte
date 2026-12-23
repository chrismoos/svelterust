<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();
</script>

<div class="blog">
	<aside>
		<h2>Posts</h2>
		<ul data-testid="post-list">
			{#each data.posts as post}
				<li><a href={resolve('/blog/[slug]', { slug: post.slug })} aria-current={page.params.slug === post.slug ? 'page' : undefined}>{post.title}</a></li>
			{/each}
			<li><a href={resolve('/blog/[slug]', { slug: 'missing' })}>A post that does not exist</a></li>
		</ul>
	</aside>
	<article>{@render children()}</article>
</div>

<style>
	.blog {
		display: grid;
		grid-template-columns: minmax(10rem, 14rem) 1fr;
		gap: 1.5rem;
	}
	@media (max-width: 40rem) {
		.blog {
			grid-template-columns: 1fr;
		}
	}
</style>
