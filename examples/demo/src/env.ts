import { defineEnvVars } from '@sveltejs/kit/env';

export const variables = defineEnvVars({
	PUBLIC_SITE_NAME: { public: true, schema: (v) => v ?? '(unset)' },
	PUBLIC_BUILD_FLAVOR: { public: true, static: true }
});
