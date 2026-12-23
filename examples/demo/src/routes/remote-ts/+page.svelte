<script lang="ts">
	import { addNote, limits, noteText, notes, toggleNote, visit, visits } from './notes.remote';

	const all = notes();
	const count = visits();
</script>

<svelte:head><title>Remote functions in TypeScript</title></svelte:head>

<h1>Remote functions in TypeScript</h1>
<p>
	SvelteKit's <code>query</code>, <code>query.batch</code>, <code>form</code>, <code>command</code> and
	<code>prerender</code> from <code>$app/server</code>, in <code>notes.remote.ts</code>, keeping the notes in Rust.
</p>
<p data-testid="limits">Up to {(await limits()).maxText} characters.</p>

<section class="card">
	<h2>New note</h2>
	<form {...addNote} data-testid="note-form">
		<label>Text <input {...addNote.fields.text.as('text')} /></label>
		{#each addNote.fields.text.issues() ?? [] as i}<p class="error" data-testid="text-issue">{i.message}</p>{/each}
		<label>Priority <input {...addNote.fields.priority.as('number')} /></label>
		{#each addNote.fields.priority.issues() ?? [] as i}<p class="error" data-testid="priority-issue">{i.message}</p>{/each}
		<label><input {...addNote.fields.pinned.as('checkbox')} /> Pinned</label>
		<label><input {...addNote.fields.tags.as('checkbox', 'work')} /> work</label>
		<label><input {...addNote.fields.tags.as('checkbox', 'home')} /> home</label>
		<button disabled={addNote.pending > 0}>Add</button>
	</form>
	{#if addNote.result}<p data-testid="note-added">Added #{addNote.result.id}: {addNote.result.text}</p>{/if}
</section>

<section class="card">
	<h2>Notes</h2>
	<ul data-testid="notes">
		{#each await all as note (note.id)}
			<li data-testid="note-{note.id}" class:done={note.done}>
				<button data-testid="toggle-{note.id}" onclick={() => toggleNote(note.id)}>{note.done ? 'Undo' : 'Done'}</button>
				<span>{note.text}</span>
				<small data-testid="meta-{note.id}">
					priority {note.priority}{note.pinned ? ', pinned' : ''}{note.tags.length ? `, ${note.tags.join(' ')}` : ''}
				</small>
			</li>
		{/each}
	</ul>
	<p data-testid="first-note">First: {await noteText(1)}</p>
</section>

<section class="card">
	<h2>Cookies</h2>
	<button data-testid="visit" onclick={() => visit()}>Visit</button>
	<span data-testid="visits">{await count}</span>
</section>

<style>
	.done span {
		text-decoration: line-through;
	}
</style>
