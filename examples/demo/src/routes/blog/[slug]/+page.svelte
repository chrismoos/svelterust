<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>{data.post.title}</title></svelte:head>

<h1 data-testid="post-title">{data.post.title}</h1>
<p>{data.post.body}</p>
<p class="muted">The layout above still has {data.posts.length} posts: page data merges the layout's.</p>
