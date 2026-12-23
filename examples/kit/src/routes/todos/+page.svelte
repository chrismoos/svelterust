<script lang="ts">
	import { enhance } from '$app/forms';
	import { count } from './todos.remote';

	let { data, form } = $props();
</script>

<h1>Todos</h1>
<p class="count">{await count()} open</p>

<form method="POST" action="?/add" use:enhance>
	<input name="text" aria-label="New todo" />
	<button>Add</button>
	{#if form?.missing}<p class="error">Write something first.</p>{/if}
</form>

<ul>
	{#each data.todos as todo (todo.id)}
		<li class:done={todo.done}>
			<form method="POST" action="?/toggle" use:enhance>
				<input type="hidden" name="id" value={todo.id} />
				<button>{todo.done ? 'Undo' : 'Done'}</button>
			</form>
			<span>{todo.text}</span>
		</li>
	{/each}
</ul>

<style>
	.done span {
		text-decoration: line-through;
	}
</style>
