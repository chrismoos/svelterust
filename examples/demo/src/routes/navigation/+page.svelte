<script lang="ts">
	import { afterNavigate, beforeNavigate, goto, preloadData } from '$app/navigation';

	let dirty = $state(false);
	let blocked = $state(0);
	let arrivals = $state<string[]>([]);
	let preloaded = $state('');

	beforeNavigate((nav) => {
		if (dirty && nav.to?.url.pathname !== '/navigation') {
			nav.cancel();
			blocked++;
		}
	});

	afterNavigate((nav) => {
		arrivals = [...arrivals, `${nav.type} from ${nav.from?.url.pathname ?? 'nowhere'}`];
	});
</script>

<h1>Navigation</h1>

<label><input type="checkbox" bind:checked={dirty} data-testid="dirty" /> Unsaved changes (blocks leaving)</label>
<p data-testid="blocked">Blocked navigations: {blocked}</p>
<p><a href="/about" data-testid="leave">Leave to /about</a></p>

<button data-testid="goto" onclick={() => goto('/blog/hello-world')}>goto('/blog/hello-world')</button>
<button
	data-testid="preload"
	onclick={async () => {
		const result = await preloadData('/blog/one-binary');
		preloaded = result.type === 'loaded' ? result.data.post.title : result.location;
	}}>preloadData('/blog/one-binary')</button
>
<p data-testid="preloaded">{preloaded}</p>

<p><a href="/about" data-sveltekit-reload data-testid="reload-link">A link with data-sveltekit-reload</a></p>
<p><a href="/blog/hello-world" data-sveltekit-preload-data="tap">Preloads on tap</a></p>

<h2>Arrivals</h2>
<ol data-testid="arrivals">
	{#each arrivals as a}<li>{a}</li>{/each}
</ol>
