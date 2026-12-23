<script lang="ts">
	import type { Snapshot } from './$types';

	let draft = $state('');

	export const snapshot: Snapshot<string> = {
		capture: () => draft,
		restore: (value) => (draft = value)
	};
</script>

<h1>Snapshots</h1>
<p>Type something, follow the link, then press back. The draft comes back.</p>
<textarea bind:value={draft} data-testid="draft" rows="4" cols="40"></textarea>
<p><a href="/about">Go somewhere else</a></p>
