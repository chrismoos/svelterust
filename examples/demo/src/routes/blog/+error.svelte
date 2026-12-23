<script lang="ts">
	import { page } from '$app/state';
</script>

<h1 data-testid="blog-error">No luck: {page.status}</h1>
<p>{page.error?.message}</p>
