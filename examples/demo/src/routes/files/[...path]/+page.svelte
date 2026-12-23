<script lang="ts">
	import { page } from '$app/state';
</script>

<h1>Files</h1>
<p data-testid="path">{page.params.path || '(root)'}</p>
<ul>
	{#each page.params.path?.split('/').filter(Boolean) ?? [] as segment}
		<li>{segment}</li>
	{/each}
</ul>
