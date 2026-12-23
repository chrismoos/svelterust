<script lang="ts">
	import { onMount } from 'svelte';
	import { session, stats as fleetStats } from './console.remote';

	type Link = ReturnType<typeof session.connect>;
	type Update = NonNullable<Link['current']>;
	type DeviceEvent = Extract<Update, { type: 'Welcome' }>['backlog'][number];

	const MAX_ROWS = 100;
	const MAX_LOG = 50;
	const REJECTION_MS = 4000;

	const stats = fleetStats();
	const s = $derived(await stats);

	let link: Link | undefined = $state();
	let operator = $state('');
	let operators: string[] = $state([]);
	let rows: DeviceEvent[] = $state([]);
	let log: { from: string; text: string; system: boolean }[] = $state([]);
	let paused = $state(false);
	let rejected = $state('');
	let filter = $state('all');
	let device = $state('');
	let note = $state('');

	const kinds = $derived(['all', ...new Set(rows.map((r) => r.kind))].sort());
	const shown = $derived(filter === 'all' ? rows : rows.filter((r) => r.kind === filter));

	function pick_operator() {
		try {
			const saved = sessionStorage.getItem('operator');
			if (saved) return saved;
			const fresh = `op-${Math.floor(100 + Math.random() * 900)}`;
			sessionStorage.setItem('operator', fresh);
			return fresh;
		} catch {
			return `op-${Math.floor(100 + Math.random() * 900)}`;
		}
	}

	let rejection_timer: ReturnType<typeof setTimeout> | undefined;

	function receive(update: Update) {
		switch (update.type) {
			case 'Welcome':
				operator = update.operator;
				rows = [...update.backlog].reverse();
				break;
			case 'Event':
				rows = [update.event, ...rows].slice(0, MAX_ROWS);
				break;
			case 'Note':
				log = [...log, { from: update.from, text: update.text, system: false }].slice(-MAX_LOG);
				break;
			case 'Pinged':
				log = [...log, { from: update.by, text: `pinged ${update.device}`, system: true }].slice(-MAX_LOG);
				break;
			case 'Operators':
				operators = update.names;
				break;
			case 'Feed':
				paused = update.paused;
				break;
			case 'Rejected':
				rejected = update.reason;
				clearTimeout(rejection_timer);
				rejection_timer = setTimeout(() => (rejected = ''), REJECTION_MS);
				break;
		}
	}

	onMount(() => {
		const socket = session.connect(pick_operator());
		link = socket;
		const stop = socket.on(receive);
		return () => {
			stop();
			socket.close();
		};
	});

	function ping_device(e: SubmitEvent) {
		e.preventDefault();
		link?.send({ type: 'Ping', device });
	}

	function post_note(e: SubmitEvent) {
		e.preventDefault();
		link?.send({ type: 'Note', text: note });
		note = '';
	}

	const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour12: false });
	const uptime = (s: number) => `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, '0')}s`;
</script>

<header>
	<div class="title">
		<strong>Fleet</strong>
		<span class="muted">operator console</span>
	</div>
	<div class="chips">
		<span class="pill" data-status={link?.status ?? 'connecting'} data-testid="status">{link?.status ?? 'connecting'}</span>
		<span class="chip" data-testid="consoles">{s.consoles} {s.consoles === 1 ? 'console' : 'consoles'} open</span>
		<span class="chip">you: <b data-testid="operator">{operator || '…'}</b></span>
	</div>
</header>

{#if link?.error}
	<p class="banner" data-testid="link-error">Disconnected: {link.error.message}</p>
{/if}

<main>
	<section class="stats">
		<h2>Fleet <span class="muted small">query_live · {stats.connected ? 'streaming' : 'idle'}</span></h2>
		<dl>
			<div><dt>Online</dt><dd data-testid="online">{s.online}</dd></div>
			<div><dt>Updating</dt><dd data-testid="updating">{s.updating}</dd></div>
			<div><dt>Events</dt><dd data-testid="events">{s.events}</dd></div>
			<div><dt>Uptime</dt><dd>{uptime(s.uptime_s)}</dd></div>
		</dl>
		<ul class="gateways">
			{#each s.gateways as g (g.gateway)}
				<li>
					<span class="gw">gw {g.gateway}</span>
					<span class="bar"><span class:busy={g.load === 100} style:width="{g.load}%"></span></span>
					<span class="pct">{g.load}%</span>
				</li>
			{/each}
		</ul>
	</section>

	<section class="feed">
		<h2>
			Devices <span class="muted small">socket · one per tab</span>
			<span class="tools">
				<select bind:value={filter} aria-label="Filter by kind">
					{#each kinds as k (k)}<option value={k}>{k}</option>{/each}
				</select>
				<button data-testid="pause" onclick={() => link?.send({ type: paused ? 'Resume' : 'Pause' })}>{paused ? 'Resume' : 'Pause'}</button>
			</span>
		</h2>
		<div class="table">
			<table>
				<thead><tr><th>Time</th><th>Event</th><th>Device</th><th>Gateway</th><th>Detail</th></tr></thead>
				<tbody data-testid="feed">
					{#each shown as r (r.seq)}
						<tr>
							<td class="mono">{time(r.at_ms)}</td>
							<td>{r.kind}</td>
							<td><button class="link mono" title="Ping this device" onclick={() => (device = r.device)}>{r.device}</button></td>
							<td class="mono">{r.gateway ?? ''}</td>
							<td class="muted">{r.detail}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	<section class="side">
		<h2>Ping a device</h2>
		<form onsubmit={ping_device}>
			<input data-testid="device" bind:value={device} placeholder="Device ID, e.g. dev-1a2b" aria-label="Device ID" />
			<button>Ping</button>
		</form>
		{#if rejected}<p class="error" data-testid="rejected">{rejected}</p>{/if}

		<h2>Operators <span class="muted small">{operators.length}</span></h2>
		<ul class="operators" data-testid="operators">
			{#each operators as name, i (i)}<li class:me={name === operator}>{name}</li>{/each}
		</ul>

		<h2>Log</h2>
		<ul class="log" data-testid="log">
			{#each log as entry, i (i)}
				<li class:system={entry.system}><b>{entry.from}</b> {entry.text}</li>
			{/each}
		</ul>
		<form onsubmit={post_note}>
			<input data-testid="note" bind:value={note} placeholder="Note to every console" aria-label="Note" />
			<button>Post</button>
		</form>
	</section>
</main>

<footer class="muted small">
	Open this page in more tabs: each holds one WebSocket, the operator list and log update in every tab,
	and a ping from one tab shows up in all of them.
</footer>

<style>
	:global(:root) {
		color-scheme: dark;
		--bg: #0e1116;
		--panel: #161b22;
		--line: #2a313c;
		--text: #d6dde6;
		--muted: #8b96a5;
		--accent: #4aa3ff;
		--good: #3fb950;
		--warn: #d29922;
		--bad: #f85149;
	}
	:global(body) {
		margin: 0;
		background: var(--bg);
		color: var(--text);
		font: 14px/1.45 system-ui, sans-serif;
	}
	header {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		align-items: center;
		justify-content: space-between;
		padding: 12px 16px;
		border-bottom: 1px solid var(--line);
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.chip,
	.pill {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 2px 10px;
		font-size: 12px;
	}
	.pill[data-status='open'] {
		color: var(--good);
		border-color: var(--good);
	}
	.pill[data-status='connecting'] {
		color: var(--warn);
		border-color: var(--warn);
	}
	.pill[data-status='closed'] {
		color: var(--bad);
		border-color: var(--bad);
	}
	.banner {
		margin: 0;
		padding: 8px 16px;
		background: #3a1d1d;
		color: var(--bad);
	}
	main {
		display: grid;
		grid-template-columns: minmax(220px, 1fr) minmax(0, 2.4fr) minmax(220px, 1fr);
		gap: 12px;
		padding: 12px 16px;
	}
	@media (max-width: 960px) {
		main {
			grid-template-columns: 1fr;
		}
	}
	section {
		background: var(--panel);
		border: 1px solid var(--line);
		border-radius: 8px;
		padding: 12px;
		min-width: 0;
	}
	h2 {
		margin: 0 0 10px;
		font-size: 13px;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.side h2:not(:first-child) {
		margin-top: 18px;
	}
	.tools {
		margin-left: auto;
		display: flex;
		gap: 6px;
		text-transform: none;
	}
	.muted {
		color: var(--muted);
	}
	.small {
		font-size: 11px;
		font-weight: normal;
		text-transform: none;
		letter-spacing: 0;
	}
	.mono {
		font-family: ui-monospace, monospace;
	}
	dl {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 8px;
		margin: 0 0 12px;
	}
	dt {
		color: var(--muted);
		font-size: 11px;
	}
	dd {
		margin: 0;
		font-size: 20px;
		font-variant-numeric: tabular-nums;
	}
	.gateways {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	.gateways li {
		display: grid;
		grid-template-columns: 40px 1fr 38px;
		gap: 8px;
		align-items: center;
		font-size: 12px;
	}
	.bar {
		height: 8px;
		background: var(--line);
		border-radius: 4px;
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
		transition: width 0.3s;
	}
	.bar span.busy {
		background: var(--warn);
	}
	.pct {
		text-align: right;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.table {
		overflow: auto;
		max-height: 70vh;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 12px;
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: normal;
		position: sticky;
		top: 0;
		background: var(--panel);
	}
	th,
	td {
		padding: 4px 6px;
		border-bottom: 1px solid var(--line);
		white-space: nowrap;
	}
	form {
		display: flex;
		gap: 6px;
	}
	input,
	select,
	button {
		font: inherit;
		color: var(--text);
		background: var(--bg);
		border: 1px solid var(--line);
		border-radius: 6px;
		padding: 5px 8px;
	}
	input {
		flex: 1;
		min-width: 0;
	}
	button {
		cursor: pointer;
	}
	button:hover {
		border-color: var(--accent);
	}
	button.link {
		border: 0;
		padding: 0;
		background: none;
		color: var(--accent);
	}
	.error {
		color: var(--bad);
		margin: 6px 0 0;
	}
	.operators {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.operators li {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 1px 8px;
		font-size: 12px;
	}
	.operators li.me {
		border-color: var(--accent);
		color: var(--accent);
	}
	.log {
		list-style: none;
		margin: 0 0 8px;
		padding: 0;
		max-height: 220px;
		overflow: auto;
		font-size: 12px;
	}
	.log li.system {
		color: var(--muted);
	}
	footer {
		padding: 0 16px 16px;
	}
</style>
