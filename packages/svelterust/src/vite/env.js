import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { rolldown } from 'rolldown';
import { validate_env_var } from '../runtime/env.js';

const runtime_env = fileURLToPath(new URL('../runtime/env.js', import.meta.url));
const posix = (/** @type {string} */ p) => p.split(path.sep).join('/');

/**
 * @typedef {{
 *   file: string | null,
 *   variables: Record<string, import('../../types/env.d.ts').EnvVarConfig<any>>,
 *   public_static: string[],
 *   public_dynamic: string[],
 *   all_public: string[],
 * }} EnvConfig
 */

/** @param {string} cwd */
export function find_env_file(cwd) {
	for (const ext of ['.ts', '.js']) {
		const candidate = path.resolve(cwd, 'src/env' + ext);
		if (fs.existsSync(candidate)) return posix(candidate);
	}
	return null;
}

/**
 * Only variables with `public: true` are exposed to the browser.
 *
 * @param {string} cwd
 * @returns {Promise<EnvConfig>}
 */
export async function load_env_config(cwd) {
	const file = find_env_file(cwd);
	if (!file) {
		return { file: null, variables: {}, public_static: [], public_dynamic: [], all_public: [] };
	}

	const bundle = await rolldown({
		input: file,
		platform: 'node',
		// The app's tsconfig extends a file that is generated from the result of this function.
		tsconfig: false,
		external: (id) => {
			if (id === file || id === '@sveltejs/kit/env' || id === 'svelterust/env') return false;
			return !id.startsWith('.') && !path.isAbsolute(id);
		},
		plugins: [
			{
				name: 'svelterust-env-entry',
				resolveId(id) {
					if (id === '@sveltejs/kit/env' || id === 'svelterust/env') return runtime_env;
					return null;
				}
			}
		]
	});
	let code;
	try {
		const out = await bundle.generate({ format: 'esm' });
		code = out.output[0].code;
	} finally {
		await bundle.close();
	}

	const tmp_dir = path.join(cwd, '.svelterust');
	fs.mkdirSync(tmp_dir, { recursive: true });
	const tmp_file = path.join(tmp_dir, `.env-config-${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2)}.mjs`);
	let mod;
	try {
		fs.writeFileSync(tmp_file, code);
		mod = await import(pathToFileURL(tmp_file).href);
	} finally {
		fs.rmSync(tmp_file, { force: true });
	}
	const variables = mod.variables;
	if (!variables || typeof variables !== 'object') {
		throw new Error(`${file} must export \`variables\` using \`defineEnvVars({ ... })\``);
	}

	/** @type {string[]} */
	const public_static = [];
	/** @type {string[]} */
	const public_dynamic = [];
	for (const [name, cfg] of Object.entries(variables)) {
		if (!/^[A-Za-z_$][\w$]*$/.test(name)) {
			throw new Error(`${file}: "${name}" is not a valid JavaScript identifier`);
		}
		if (!cfg?.public) continue;
		if (cfg.static) public_static.push(name);
		else public_dynamic.push(name);
	}
	public_static.sort();
	public_dynamic.sort();
	const all_public = [...public_static, ...public_dynamic].sort();
	return { file, variables, public_static, public_dynamic, all_public };
}

/**
 * @param {EnvConfig} env_config
 * @param {Record<string, string>} raw_env
 * @returns {Record<string, any>}
 */
export function resolve_static_public_env(env_config, raw_env) {
	/** @type {Record<string, any>} */
	const out = {};
	for (const name of env_config.public_static) {
		out[name] = validate_env_var(name, raw_env[name], env_config.variables[name]);
	}
	return out;
}

/**
 * @param {EnvConfig} env_config
 * @param {Record<string, string>} raw_env
 */
export function public_env_module(env_config, raw_env) {
	if (!env_config.file || env_config.all_public.length === 0) {
		return 'export {};\n';
	}
	const static_values = resolve_static_public_env(env_config, raw_env);
	const lines = [];
	if (env_config.public_dynamic.length > 0) {
		lines.push(`import { variables } from ${JSON.stringify(env_config.file)};`);
		lines.push(`import { validate_env_var } from ${JSON.stringify(posix(runtime_env))};`);
		lines.push('const __env = globalThis.__svelterust_env ?? {};');
	}
	for (const name of env_config.public_static) {
		lines.push(`export const ${name} = ${JSON.stringify(static_values[name])};`);
	}
	for (const name of env_config.public_dynamic) {
		lines.push(
			`export const ${name} = validate_env_var(${JSON.stringify(name)}, __env[${JSON.stringify(name)}], variables[${JSON.stringify(name)}]);`
		);
	}
	return lines.join('\n') + '\n';
}

/**
 * @param {EnvConfig} env_config
 * @param {string} out_dir directory holding `ambient.d.ts` (`.svelterust`)
 */
export function public_env_types(env_config, out_dir) {
	if (!env_config.file || env_config.all_public.length === 0) {
		return "declare module '$app/env/public' {\n\texport {};\n}\n";
	}
	const rel = posix(path.relative(out_dir, env_config.file)).replace(/\.(ts|js)$/, '');
	const import_path = rel.startsWith('.') ? rel : './' + rel;
	const lines = ["declare module '$app/env/public' {"];
	for (const name of env_config.all_public) {
		const cfg = env_config.variables[name];
		if (cfg?.description) {
			lines.push(`\t/** ${cfg.description.replaceAll('*/', '*\\/')} */`);
		}
		let type = 'string';
		if (typeof cfg?.schema === 'function') {
			type = `ReturnType<typeof import(${JSON.stringify(import_path)}).variables.${name}.schema>`;
		} else if (cfg?.schema && typeof cfg.schema === 'object' && '~standard' in cfg.schema) {
			type = `NonNullable<typeof import(${JSON.stringify(import_path)}).variables.${name}.schema['~standard']['types']>['output']`;
		}
		lines.push(`\texport const ${name}: ${type};`);
	}
	lines.push('}', '');
	return lines.join('\n');
}
