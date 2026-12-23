<script lang="ts">
	import { scaled } from './data.remote';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1>Transport</h1>
<p>Rust sends <code>Encoded&lt;Vector&gt;</code>; the <code>transport</code> hook in <code>src/hooks.ts</code> makes it a class instance.</p>
<p data-testid="length">Length of the load's vector: {data.point.length()}</p>
<p data-testid="remote-length">Length of the remote query's vector: {(await scaled(2)).length()}</p>
