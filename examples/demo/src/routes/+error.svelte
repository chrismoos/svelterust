<script lang="ts">
	import { page } from '$app/state';
</script>

<svelte:head><title>{page.status}</title></svelte:head>

<div class="card">
	<h1 data-testid="error-status">{page.status}</h1>
	<p data-testid="error-message">{page.error?.message}</p>
	{#if page.error?.id}<p data-testid="error-id">Reference: {page.error.id}</p>{/if}
</div>
