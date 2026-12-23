/**
 * @template {Record<string, import('../../types/env.d.ts').EnvVarConfig<any>>} T
 * @param {T} variables
 * @returns {T}
 */
export function defineEnvVars(variables) {
	return variables;
}

/**
 * Without a schema, the variable must be set. An empty string is valid.
 *
 * @param {string} name
 * @param {string | undefined} raw
 * @param {import('../../types/env.d.ts').EnvVarConfig<any>} config
 */
export function validate_env_var(name, raw, config) {
	const schema = config?.schema;
	if (!schema) {
		if (raw === undefined) {
			throw new Error(`Environment variable ${name} is not set`);
		}
		return raw;
	}
	if (typeof schema === 'function') {
		return schema(raw);
	}
	if (typeof schema === 'object' && '~standard' in schema) {
		const result = schema['~standard'].validate(raw);
		if (result && typeof result.then === 'function') {
			throw new Error(`Environment variable ${name} uses an async schema, which is not supported`);
		}
		if (result.issues) {
			const detail = result.issues.map((i) => i.message).join(', ');
			throw new Error(`Invalid environment variable ${name}: ${detail}`);
		}
		return result.value;
	}
	throw new Error(`Invalid schema for environment variable ${name}`);
}
