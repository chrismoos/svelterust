<script lang="ts">
	import RowView from './Row.svelte';
	import type { Row } from './rows';

	let { rows }: { rows: Row[] } = $props();
</script>

<table>
	<thead><tr><th>Id</th><th>Name</th><th>Email</th><th>Score</th><th>Tags</th></tr></thead>
	<tbody>
		{#each rows as row (row.id)}<RowView {row} />{/each}
	</tbody>
</table>
