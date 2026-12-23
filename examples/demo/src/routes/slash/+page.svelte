<script lang="ts">
	import { page } from '$app/state';
</script>

<h1 data-testid="slash">{page.url.pathname}</h1>
<p>This route sets <code>TRAILING_SLASH = TrailingSlash::Always</code>, so <code>/slash</code> redirects here.</p>
