<script>
	import { onMount, tick } from 'svelte';

	/**
	 * @type {{
	 *   components: any[],
	 *   data: Record<string, any>[],
	 *   form: any,
	 *   params: Record<string, string>,
	 *   announce?: boolean,
	 *   instances?: any[],
	 *   on_mount?: () => void,
	 *   on_error?: (error: unknown, reset: () => void) => void,
	 * }}
	 */
	let { components, data, form, params, announce = false, instances = [], on_mount, on_error } = $props();

	let mounted = $state(false);
	let navigated = $state(false);
	let title = $state(/** @type {string | null} */ (null));

	onMount(() => {
		mounted = true;
		on_mount?.();
	});

	$effect.pre(() => {
		components;
		if (!mounted) return;
		navigated = true;
		tick().then(() => {
			title = document.title || 'untitled page';
		});
	});
</script>

{#snippet level(/** @type {number} */ i)}
	{@const Component = components[i]}
	{#if i < components.length - 1}
		<Component bind:this={instances[i]} data={data[i]} {params}>
			{@render level(i + 1)}
		</Component>
	{:else}
		<Component bind:this={instances[i]} data={data[i]} {form} {params} />
	{/if}
{/snippet}

<!-- A page that throws while rendering during a client navigation would otherwise leave the
	old page on screen with the URL already changed. The boundary hands the error to the client,
	which swaps in the error page and resets the boundary to render it. -->
<svelte:boundary onerror={(error, reset) => on_error?.(error, reset)}>
	{@render level(0)}
</svelte:boundary>

{#if mounted && announce}
	<div id="svelte-announcer" aria-live="assertive" aria-atomic="true" style="position: absolute; left: 0; top: 0; clip: rect(0 0 0 0); clip-path: inset(50%); overflow: hidden; white-space: nowrap; width: 1px; height: 1px">
		{#if navigated}{title}{/if}
	</div>
{/if}
