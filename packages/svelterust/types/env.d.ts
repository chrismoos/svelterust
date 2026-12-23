import type { StandardSchema } from './remote.d.ts';

export interface EnvVarConfig<T = string> {
	/**
	 * Whether the environment variable is exposed to the browser through `$app/env/public`.
	 * Private environment variables live in Rust (`svelterust::env::private` and
	 * `routes::env::static_private`).
	 * @default false
	 */
	public?: boolean;
	/**
	 * Whether the value is inlined at build time instead of read from the server environment at
	 * runtime.
	 * @default false
	 */
	static?: boolean;
	/**
	 * A Standard Schema validator or function applied to the raw value. Returning `undefined`
	 * marks the variable optional. Without a schema, the variable must be set (empty string is
	 * valid).
	 */
	schema?: StandardSchema | ((value: string | undefined) => T);
	/** Optional description emitted into generated types. */
	description?: string;
}

/**
 * Declares environment variables in `src/env.ts`. Only variables with `public: true` are exposed
 * through `$app/env/public` and sent to the browser.
 */
export function defineEnvVars<const T extends Record<string, EnvVarConfig<any>>>(variables: T): T;
