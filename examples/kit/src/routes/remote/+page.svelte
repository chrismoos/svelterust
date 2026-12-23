<script lang="ts">
	import { addTodo, todos, toggleTodo } from './todos.remote';
</script>

<h1>Remote todos</h1>
<p>SvelteKit's <code>query</code>, <code>form(schema, fn)</code> and <code>command</code>, each handled by Rust.</p>

<form {...addTodo}>
	<input {...addTodo.fields.text.as('text')} aria-label="New todo" />
	<button>Add</button>
	{#each addTodo.fields.text.issues() ?? [] as issue}<p class="error">{issue.message}</p>{/each}
</form>
{#if addTodo.result}<p class="added">Added {addTodo.result.text}.</p>{/if}

<ul>
	{#each await todos() as todo (todo.id)}
		<li class:done={todo.done}>
			<button onclick={() => toggleTodo(todo.id)}>{todo.done ? 'Undo' : 'Done'}</button>
			<span>{todo.text}</span>
		</li>
	{/each}
</ul>

<style>
	.done span {
		text-decoration: line-through;
	}
</style>
