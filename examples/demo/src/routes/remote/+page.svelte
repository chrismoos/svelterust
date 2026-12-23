<script lang="ts">
	import { like, likes, likes_of } from '#lib/likes.remote';
	import { entries, flag, preview, rules, shout, sign } from './data.remote';

	const MAX_MESSAGE = 140;
	/** A hand-written Standard Schema. */
	const short = {
		'~standard': {
			version: 1 as const,
			vendor: 'demo',
			validate: (v: unknown) => {
				const message = String((v as Record<string, unknown>).message ?? '');
				return message.length > MAX_MESSAGE
					? { issues: [{ message: 'Too long, checked before sending.', path: ['message'] }] }
					: { value: v };
			}
		}
	};
	const signing = sign.preflight(short);

	const count = likes('remote-page');
	const book = entries();
</script>

<svelte:head><title>Remote functions</title></svelte:head>

<h1>Remote functions</h1>
<p>
	These are Rust functions in <code>*.remote.rs</code> files, imported by this component and called like local
	functions. During server rendering they run in-process; in the browser they become requests.
</p>

<section class="card">
	<h2>Query and command</h2>
	<button data-testid="like" onclick={() => like('remote-page').updates(count)}>
		♥ <span data-testid="likes">{await count}</span>
	</button>
</section>

<section class="card">
	<h2>Batched query</h2>
	<ul data-testid="batched">
		{#each ['alpha', 'beta', 'remote-page'] as key}
			<li>{key}: {await likes_of(key)}</li>
		{/each}
	</ul>
</section>

<section class="card">
	<h2>Guestbook</h2>
	<form {...signing} data-testid="sign-form">
		<label>Name <input {...signing.fields.name.as('text')} /></label>
		{#each signing.fields.name.issues() ?? [] as i}<p class="error" data-testid="name-issue">{i.message}</p>{/each}
		<label>Message <input {...signing.fields.message.as('text')} /></label>
		{#each signing.fields.message.issues() ?? [] as i}<p class="error" data-testid="message-issue">{i.message}</p>{/each}
		<button disabled={signing.pending > 0}>Sign</button>
		<button {...preview.buttonProps} data-testid="preview">Preview</button>
	</form>
	{#if signing.failure}<p class="error" data-testid="sign-failure">{signing.failure}</p>{/if}
	{#if signing.result}<p data-testid="sign-result">Thanks, {signing.result.name}.</p>{/if}
	{#if preview.result}<p data-testid="preview-result">{preview.result.shouted}</p>{/if}
	<ul data-testid="entries">
		{#each await book as entry, index}
			{@const flagging = flag.for(index)}
			<li>
				<b>{entry.name}</b>: {entry.message}
				<form {...flagging} style="display: inline">
					<input type="hidden" name="index" value={index} />
					<button data-testid="flag-{index}">{flagging.result ? 'Flagged' : 'Flag'}</button>
				</form>
			</li>
		{/each}
	</ul>
</section>

<section class="card">
	<h2>Validated query</h2>
	<p data-testid="shout">{await shout('  hello  ')}</p>
</section>

<section class="card">
	<h2>Prerendered rules</h2>
	<ol data-testid="rules">
		{#each await rules() as rule}<li>{rule}</li>{/each}
	</ol>
</section>
