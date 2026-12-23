<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1 data-testid="item">Item #{data.id}</h1>
<p>Twice that is {data.double}.</p>
