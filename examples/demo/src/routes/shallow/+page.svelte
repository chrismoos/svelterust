<script lang="ts">
	import { pushState } from '$app/navigation';
	import { page } from '$app/state';

	const photos = ['Mountains', 'Coast', 'Forest'];
</script>

<h1>Shallow routing</h1>
<p>Opening a photo adds a history entry without a navigation. Press back to close it.</p>
<ul>
	{#each photos as photo}
		<li>
			<a
				href="/shallow?photo={photo}"
				onclick={(e) => {
					e.preventDefault();
					pushState(`/shallow?photo=${photo}`, { selected: photo });
				}}>{photo}</a
			>
		</li>
	{/each}
</ul>
{#if page.state.selected}
	<div class="card" role="dialog" data-testid="modal">
		<h2>{page.state.selected}</h2>
		<button onclick={() => history.back()}>Close</button>
	</div>
{/if}
