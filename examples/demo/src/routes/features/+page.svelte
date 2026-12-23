<svelte:head><title>Features</title></svelte:head>

<h1>Everything else</h1>
<ul class="features">
	<li><a href="/about">Prerendered page with a universal option</a></li>
	<li><a href="/de/ueber-uns">Rerouted URL (<code>reroute</code> in hooks.ts)</a></li>
	<li><a href="/spa">Client-only page (<code>ssr = false</code>)</a></li>
	<li><a href="/static-page">No-JavaScript page (<code>CSR = false</code>)</a></li>
	<li><a href="/items/42">Parameter matcher: <code>[id=integer]</code></a> and <a href="/items/forty-two">its fallback</a></li>
	<li><a href="/files/docs/guide/intro.md">Rest parameter: <code>[...path]</code></a></li>
	<li><a href="/lang">Optional parameter</a> and <a href="/lang/fr">with a value</a></li>
	<li><a href="/pricing">Route group with its own layout</a></li>
	<li><a href="/landing">Layout reset (<code>+page@.svelte</code>)</a></li>
	<li><a href="/parent/child">Parent data in Rust loads</a></li>
	<li><a href="/shallow">Shallow routing with <code>pushState</code></a></li>
	<li><a href="/snapshot">Snapshots</a></li>
	<li><a href="/upload">File upload with <code>Multipart</code></a></li>
	<li><a href="/env">Environment variables</a></li>
	<li><a href="/stream">Streamed load data</a></li>
	<li><a href="/remote">Remote functions (query, command, form, prerender)</a></li>
	<li><a href="/remote-ts">TypeScript remote functions calling Rust</a></li>
	<li><a href="/transport">Custom types with the <code>transport</code> hook</a></li>
	<li><a href="/async">Async components (<code>await</code> in markup and script)</a></li>
	<li><a href="/slash/">Trailing slash: always</a></li>
	<li><a href="/redirects/server">Redirect from a Rust load</a> and <a href="/redirects/universal">from a universal load</a></li>
	<li><a href="/errors/expected">Expected error</a>, <a href="/errors/unexpected">unexpected error</a>, <a href="/errors/universal">error in a universal load</a></li>
	<li><a href="/nowhere">Unknown route</a></li>
	<li><a href="/api/todos" data-sveltekit-reload>JSON endpoint</a></li>
</ul>
