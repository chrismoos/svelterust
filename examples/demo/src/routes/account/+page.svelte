<script lang="ts">
	import { enhance } from '$app/forms';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<svelte:head><title>Account</title></svelte:head>

<h1>Account</h1>
<p data-testid="account-name">Hello, {data.user.name}.</p>
<form method="POST" action="?/logout" use:enhance>
	<button data-testid="logout">Sign out</button>
</form>
