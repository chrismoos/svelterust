<script lang="ts">
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1 data-testid="greeting">{data.greeting}</h1>
<p><a href="/lang">default</a> · <a href="/lang/fr">fr</a> · <a href="/lang/de">de</a></p>
