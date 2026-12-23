import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, expect, test } from 'vitest';
import { copy_dir } from '../src/vite/copy.js';

/** @type {string[]} */
const dirs = [];

function temp() {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'svelterust-copy-'));
	dirs.push(dir);
	return dir;
}

afterEach(() => {
	for (const dir of dirs.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

test('copies nested files and merges into an existing directory', () => {
	const from = temp();
	const to = temp();
	fs.mkdirSync(path.join(from, 'a/b'), { recursive: true });
	fs.writeFileSync(path.join(from, 'top.txt'), 'top');
	fs.writeFileSync(path.join(from, 'a/b/deep.txt'), 'deep');
	fs.writeFileSync(path.join(to, 'kept.txt'), 'kept');
	fs.writeFileSync(path.join(to, 'top.txt'), 'old');

	copy_dir(from, to);

	expect(fs.readFileSync(path.join(to, 'top.txt'), 'utf8')).toBe('top');
	expect(fs.readFileSync(path.join(to, 'a/b/deep.txt'), 'utf8')).toBe('deep');
	expect(fs.readFileSync(path.join(to, 'kept.txt'), 'utf8')).toBe('kept');
});

test('creates the destination and keeps file modes', () => {
	const from = temp();
	const to = path.join(temp(), 'new/dir');
	fs.writeFileSync(path.join(from, 'run.sh'), '#!/bin/sh\n');
	fs.chmodSync(path.join(from, 'run.sh'), 0o755);

	copy_dir(from, to);

	expect(fs.statSync(path.join(to, 'run.sh')).mode & 0o777).toBe(0o755);
});
