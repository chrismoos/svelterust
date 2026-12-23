<script lang="ts">
	import { counter, failing, echo, reverse, countdown, members_only, room } from './feed.remote';

	const count = counter(10);
	const broken = failing();

	const shouts = echo.connect('> ');
	let shout = $state('');

	const bytes = reverse.connect();
	const numbers = countdown.connect();
	let counted: number[] = $state([]);
	numbers.on((n) => (counted = [...counted, n]));

	const denied = members_only.connect();

	const name = `tab-${Math.floor(Math.random() * 1000)}`;
	const chat = room.connect(name);
	let heard: string[] = $state([]);
	chat.on((m) => (heard = [...heard, `${m.from}: ${m.text}`]));
	let line = $state('');
</script>

<h1>Live queries and sockets</h1>
<a href="/" data-testid="leave">Leave</a>

<section>
	<h2>query_live</h2>
	<p>Counter: <span data-testid="count">{await count}</span> <span data-testid="count-done">{count.done ? 'done' : 'counting'}</span></p>
	<p>Failing: <span data-testid="broken">{broken.current ?? '…'}</span> <span data-testid="broken-error">{broken.error?.message ?? ''}</span></p>
</section>

<section>
	<h2>socket</h2>
	<p>Echo <span data-testid="echo-status">{shouts.status}</span>: <span data-testid="echo">{shouts.current?.text ?? ''}</span></p>
	<form onsubmit={(e) => (e.preventDefault(), shouts.send({ text: shout }), (shout = ''))}>
		<input data-testid="shout" bind:value={shout} />
		<button>Shout</button>
	</form>
	<p>
		Reverse: <span data-testid="reversed">{bytes.current ? Array.from(bytes.current).join(',') : ''}</span>
		<button data-testid="send-bytes" onclick={() => bytes.send(new Uint8Array([1, 2, 3]))}>Send 1,2,3</button>
	</p>
	<p>Countdown <span data-testid="countdown-status">{numbers.status}</span>: <span data-testid="countdown">{counted.join(',')}</span></p>
	<p>Members only <span data-testid="denied-status">{denied.status}</span>: <span data-testid="denied">{denied.error ? `${denied.error.status} ${denied.error.message}` : ''}</span></p>
</section>

<section>
	<h2>Chat room</h2>
	<p>You are <span data-testid="me">{name}</span>, <span data-testid="chat-status">{chat.status}</span></p>
	<form onsubmit={(e) => (e.preventDefault(), chat.send({ text: line }), (line = ''))}>
		<input data-testid="line" bind:value={line} />
		<button>Say</button>
	</form>
	<ul data-testid="heard">
		{#each heard as h, i (i)}<li>{h}</li>{/each}
	</ul>
</section>
