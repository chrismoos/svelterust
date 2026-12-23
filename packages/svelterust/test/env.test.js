import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { expect, test } from 'vitest';
import { defineEnvVars, validate_env_var } from '../src/runtime/env.js';
import { load_env_config, public_env_module, public_env_types } from '../src/vite/env.js';

test('validate_env_var requires unset variables without a schema and accepts empty strings', () => {
	expect(() => validate_env_var('PUBLIC_KEY', undefined, { public: true })).toThrow(/not set/);
	expect(validate_env_var('PUBLIC_KEY', '', { public: true })).toBe('');
	expect(validate_env_var('PUBLIC_KEY', 'abc', { public: true })).toBe('abc');
});

test('validate_env_var supports function validators and Standard Schema', () => {
	expect(validate_env_var('PUBLIC_OPT', undefined, { public: true, schema: (v) => v ?? 'fallback' })).toBe('fallback');
	const num_schema = {
		'~standard': {
			version: 1,
			vendor: 'test',
			validate: (v) => {
				const n = Number(v);
				return Number.isFinite(n) ? { value: n } : { issues: [{ message: 'expected number' }] };
			}
		}
	};
	expect(validate_env_var('PUBLIC_PORT', '8080', { public: true, schema: num_schema })).toBe(8080);
	expect(() => validate_env_var('PUBLIC_PORT', 'nope', { public: true, schema: num_schema })).toThrow(/expected number/);
});

test('load_env_config returns an empty allowlist when src/env.ts is absent', async () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'svelterust-env-'));
	try {
		const cfg = await load_env_config(dir);
		expect(cfg.file).toBeNull();
		expect(cfg.all_public).toEqual([]);
		expect(public_env_module(cfg, { SECRET: 'nope', PUBLIC_UNDECLARED: 'nope' })).toBe('export {};\n');
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});

test('load_env_config works before the generated tsconfig exists', async () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'svelterust-env-'));
	try {
		fs.mkdirSync(path.join(dir, 'src'));
		fs.writeFileSync(path.join(dir, 'tsconfig.json'), JSON.stringify({ extends: './.svelterust/tsconfig.json' }));
		fs.writeFileSync(
			path.join(dir, 'src/env.ts'),
			`import { defineEnvVars } from 'svelterust/env';\nexport const variables = defineEnvVars({ PUBLIC_NAME: { public: true, static: true } });\n`
		);
		const cfg = await load_env_config(dir);
		expect(cfg.public_static).toEqual(['PUBLIC_NAME']);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});

test('load_env_config separates public static, public dynamic, and ignores private variables', async () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'svelterust-env-'));
	try {
		fs.mkdirSync(path.join(dir, 'src'), { recursive: true });
		fs.writeFileSync(
			path.join(dir, 'src/env.ts'),
			`import { defineEnvVars } from '@sveltejs/kit/env';
export const variables = defineEnvVars({
	PUBLIC_BUILD: { public: true, static: true },
	PUBLIC_SITE: { public: true, schema: (v: string | undefined) => v ?? 'default' },
	PRIVATE_KEY: { public: false }
});
`
		);
		const cfg = await load_env_config(dir);
		expect(cfg.public_static).toEqual(['PUBLIC_BUILD']);
		expect(cfg.public_dynamic).toEqual(['PUBLIC_SITE']);
		expect(cfg.all_public).toEqual(['PUBLIC_BUILD', 'PUBLIC_SITE']);

		const mod = public_env_module(cfg, { PUBLIC_BUILD: 'prod', PRIVATE_KEY: 'secret' });
		expect(mod).toContain('export const PUBLIC_BUILD = "prod";');
		expect(mod).toContain('export const PUBLIC_SITE = validate_env_var("PUBLIC_SITE"');
		expect(mod).not.toContain('PRIVATE_KEY');

		const dts = public_env_types(cfg, path.join(dir, '.svelterust'));
		expect(dts).toContain("declare module '$app/env/public'");
		expect(dts).toContain('export const PUBLIC_BUILD: string;');
		expect(dts).toContain('export const PUBLIC_SITE: ReturnType<typeof import("../src/env").variables.PUBLIC_SITE.schema>;');
		expect(dts).not.toContain('PRIVATE_KEY');
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});

test('defineEnvVars returns the object unchanged', () => {
	const vars = defineEnvVars({ PUBLIC_A: { public: true } });
	expect(vars.PUBLIC_A.public).toBe(true);
});
