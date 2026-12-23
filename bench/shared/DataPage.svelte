<script lang="ts">
	import type { Row } from './rows';

	/** Renders few rows, so the page measures the data path. */
	let { data }: { data: { rows: Row[] } } = $props();
</script>

<h1>Data</h1>
<p>{data.rows.length} rows, first {data.rows[0].name}, last {data.rows[data.rows.length - 1].email}</p>
