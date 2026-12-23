<script lang="ts">
	import { enhance } from '$app/forms';
	import type { PageProps } from './$types';

	let { form }: PageProps = $props();
</script>

<h1>Upload</h1>
<form method="POST" enctype="multipart/form-data" use:enhance>
	<input type="file" name="file" data-testid="file" />
	<button>Upload</button>
</form>
{#if typeof form === 'string'}
	<p class="error" data-testid="upload-error">{form}</p>
{:else if form}
	<p data-testid="upload-result">Received {form.name}, {form.size} bytes.</p>
{/if}
