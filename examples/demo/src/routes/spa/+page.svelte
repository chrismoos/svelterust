<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1>Client-only</h1>
<p data-testid="spa">Rendered in the browser. Window width when it loaded: {data.width}px.</p>
