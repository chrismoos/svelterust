<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1>{data.section}</h1>
<p data-testid="parent-result">The child computed {data.result} from its parent's multiplier of {data.multiplier}.</p>
