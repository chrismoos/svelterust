<script lang="ts">
	import { browser } from '$app/env';

	// Throws only in the browser, so that prerendering the page works.
	if (browser) throw new Error('boom: render failure');
</script>

<h1 data-testid="boom">unreachable</h1>
