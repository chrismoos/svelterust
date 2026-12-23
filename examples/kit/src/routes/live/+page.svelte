<script lang="ts">
	import { ticks } from './ticks.remote';

	const live = ticks();

	let echoed = $state('');
	let ws: WebSocket | undefined;

	function shout() {
		ws ??= new WebSocket(new URL('/rust/echo', location.href.replace(/^http/, 'ws')));
		const send = () => ws!.send('hello');
		ws.onmessage = (e) => (echoed = e.data);
		if (ws.readyState === WebSocket.OPEN) send();
		else ws.addEventListener('open', send, { once: true });
	}
</script>

<h1>Live</h1>
<p>SvelteKit's <code>query.live</code>, with each value from Rust.</p>
<p class="tick">{await live}</p>
<p class="state">{live.done ? 'done' : 'live'}</p>

<p>A plain Rust WebSocket route, mounted with <code>KitApp::routes</code>:</p>
<button onclick={shout}>Echo</button>
<p class="echoed">{echoed}</p>
