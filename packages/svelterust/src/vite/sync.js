import fs from 'node:fs';
import path from 'node:path';
import { public_env_types } from './env.js';

const posix = (/** @type {string} */ p) => p.split(path.sep).join('/');

/** @param {string} file @param {string} content */
function write_if_changed(file, content) {
	if (fs.existsSync(file) && fs.readFileSync(file, 'utf8') === content) return;
	fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.writeFileSync(file, content);
}

/**
 * Rust writes the `$types` of each route, because it has the data types.
 *
 * @param {string} cwd
 * @param {{ lib: string, routes: string }} opts
 * @param {import('./env.js').EnvConfig} env_config
 */
export function write_project_files(cwd, opts, env_config) {
	const dir = path.join(cwd, '.svelterust');
	const rel = (/** @type {string} */ p) => posix(path.relative(dir, p)) || '.';
	const src = path.join(cwd, 'src');
	const types_dir = path.join(path.dirname(new URL(import.meta.url).pathname), '../../types');
	const kit_types = posix(path.relative(dir, path.join(types_dir, 'kit.d.ts')));
	const env_types = posix(path.relative(dir, path.join(types_dir, 'env.d.ts')));

	const tsconfig = {
		compilerOptions: {
			paths: {
				'#lib': [rel(opts.lib)],
				// Finds generated declarations, such as those of `*.remote.rs` files.
				'#lib/*': [rel(opts.lib) + '/*', './types/' + posix(path.relative(cwd, opts.lib)) + '/*'],
				'@sveltejs/kit': [kit_types],
				'@sveltejs/kit/env': [env_types]
			},
			rootDirs: [rel(cwd), './types'],
			verbatimModuleSyntax: true,
			isolatedModules: true,
			lib: ['esnext', 'DOM', 'DOM.Iterable'],
			moduleResolution: 'bundler',
			module: 'esnext',
			noEmit: true,
			target: 'esnext',
			allowJs: true,
			checkJs: true,
			strict: true,
			skipLibCheck: true
		},
		include: [
			'./ambient.d.ts',
			'./types/**/$types.d.ts',
			'./types/**/*.ts',
			`${rel(src)}/**/*.js`,
			`${rel(src)}/**/*.ts`,
			`${rel(src)}/**/*.svelte`,
			`${rel(path.join(cwd, 'tests'))}/**/*.ts`
		],
		exclude: [`${rel(path.join(cwd, 'node_modules'))}/**`, `${rel(path.join(cwd, 'build'))}/**`]
	};
	write_if_changed(path.join(dir, 'tsconfig.json'), JSON.stringify(tsconfig, null, '\t') + '\n');

	// `skipLibCheck` would hide a broken generated type behind `any`.
	const types_check = {
		extends: './tsconfig.json',
		compilerOptions: { skipLibCheck: false, noEmit: true },
		include: ['./ambient.d.ts', './types/**/*.d.ts'],
		exclude: []
	};
	write_if_changed(path.join(dir, 'tsconfig.types.json'), JSON.stringify(types_check, null, '\t') + '\n');

	const ambient = ['/// <reference types="svelterust" />', '', public_env_types(env_config, dir)].join('\n');
	write_if_changed(path.join(dir, 'ambient.d.ts'), ambient);
	write_if_changed(path.join(dir, '.gitignore'), '*\n');
}
