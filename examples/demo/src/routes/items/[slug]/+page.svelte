<script lang="ts">
	import type { PageProps } from './$types';

	let { params }: PageProps = $props();
</script>

<h1 data-testid="item-slug">Not a number: {params.slug}</h1>
