<script lang="ts">
	import type { Row } from './rows';

	const HIGH_SCORE = 500;
	let { row }: { row: Row } = $props();
	const percent = $derived((row.score / 10).toFixed(1));
</script>

<tr class:high={row.score > HIGH_SCORE}>
	<td>{row.id}</td>
	<td><a href="/users/{row.id}">{row.name}</a></td>
	<td>{row.email}</td>
	<td>{percent}%</td>
	<td>
		{#each row.tags as tag}<span class="tag">{tag}</span>{/each}
	</td>
</tr>
