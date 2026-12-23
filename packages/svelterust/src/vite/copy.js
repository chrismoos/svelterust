import fs from 'node:fs';
import path from 'node:path';

/**
 * `fs.cpSync` creates each file write-only first, which fails on some mounted filesystems.
 *
 * @param {string} from
 * @param {string} to
 */
export function copy_dir(from, to) {
	fs.mkdirSync(to, { recursive: true });
	for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
		const source = path.join(from, entry.name);
		const target = path.join(to, entry.name);
		if (entry.isDirectory()) copy_dir(source, target);
		else fs.copyFileSync(source, target);
	}
}
