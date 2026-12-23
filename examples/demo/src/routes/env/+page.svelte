<script lang="ts">
	import { PUBLIC_BUILD_FLAVOR, PUBLIC_SITE_NAME } from '$app/env/public';
	import { browser, dev, version } from '$app/env';
</script>

<h1>Environment</h1>
<dl>
	<dt>PUBLIC_SITE_NAME, read from the server's environment at runtime</dt>
	<dd data-testid="dynamic">{PUBLIC_SITE_NAME}</dd>
	<dt>PUBLIC_BUILD_FLAVOR, inlined from .env at build time</dt>
	<dd data-testid="static">{PUBLIC_BUILD_FLAVOR}</dd>
	<dt>Rendering in the browser</dt>
	<dd data-testid="browser">{browser}</dd>
	<dt>Development build</dt>
	<dd>{dev}</dd>
	<dt>App version</dt>
	<dd>{version}</dd>
</dl>
