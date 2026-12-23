<script lang="ts">
	import Table from './Table.svelte';
	import { rows } from './rows';

	/** Rows are built in the component, so the page measures rendering alone. */
	const RENDERED_ROWS = 500;
	const all = rows(RENDERED_ROWS);
</script>

<h1>Render</h1>
<Table rows={all} />
