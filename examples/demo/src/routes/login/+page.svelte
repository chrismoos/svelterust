<script lang="ts">
	import { enhance } from '$app/forms';
	import type { PageProps } from './$types';

	let { form }: PageProps = $props();
</script>

<svelte:head><title>Sign in</title></svelte:head>

<h1>Sign in</h1>
<p>Any name works. The password is <code>hunter2</code>. The session lives in an HTTP-only cookie set from Rust.</p>
<form method="POST" use:enhance data-testid="login-form">
	<label>Name <input name="name" value={form?.name ?? ''} /></label>
	<label>Password <input name="password" type="password" /></label>
	<button>Sign in</button>
	{#if form?.incorrect}<p class="error" data-testid="login-error">Wrong name or password.</p>{/if}
</form>
