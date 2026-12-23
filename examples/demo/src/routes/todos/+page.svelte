<script lang="ts">
	import { enhance } from '$app/forms';
	import { invalidate } from '$app/navigation';
	import type { PageProps } from './$types';

	let { data, form }: PageProps = $props();
	let pending = $state(false);
</script>

<svelte:head><title>Todos</title></svelte:head>

<h1>Todos</h1>
<p>
	Form actions in Rust. With JavaScript the forms submit through <code>use:enhance</code>, without it they post and
	reload. Either way the same Rust function runs.
</p>

<form
	method="POST"
	action="?/create"
	data-testid="create-form"
	use:enhance={() => {
		pending = true;
		return async ({ update }) => {
			await update();
			pending = false;
		};
	}}
>
	<input name="text" placeholder="What needs doing?" value={form && 'text' in form ? form.text : ''} autocomplete="off" />
	<button disabled={pending}>Add</button>
	{#if form && 'missing' in form && form.missing}<p class="error" data-testid="form-error">Enter some text.</p>{/if}
	{#if form && 'too_long' in form && form.too_long}<p class="error" data-testid="form-error">That is too long.</p>{/if}
	{#if form && 'created' in form}<p data-testid="created">Added “{form.created.text}”.</p>{/if}
</form>

<ul data-testid="todos">
	{#each data.todos as todo (todo.id)}
		<li class:done={todo.done}>
			<form method="POST" action="?/toggle" use:enhance style="display: inline">
				<input type="hidden" name="id" value={todo.id} />
				<button aria-label="toggle {todo.text}">{todo.done ? '✔' : '○'}</button>
			</form>
			<span>{todo.text}</span>
			<form method="POST" action="?/delete" use:enhance style="display: inline">
				<input type="hidden" name="id" value={todo.id} />
				<button aria-label="delete {todo.text}">✕</button>
			</form>
		</li>
	{/each}
</ul>

<button data-testid="refresh" onclick={() => invalidate('app:todos')}>Reload from server</button>

<style>
	.done span {
		text-decoration: line-through;
		color: var(--muted);
	}
	li {
		list-style: none;
		margin: 0.25rem 0;
	}
	ul {
		padding: 0;
	}
</style>
