// Usage: node check.mjs <suite label> <playwright line-reporter log>
// Fails on a failure that known-failures.json does not list, and on a listed test that passes.
import fs from 'node:fs';
import path from 'node:path';

const FAILURE = /^\s+\d+\) \[([^\]]+)\] › ([^:]+):\d+:\d+ › (.+?)\s*─*\s*$/;
const SUMMARY = /^\s+\d+ (passed|failed|flaky)/;

/** @param {string} log */
export function failures(log) {
	const out = new Set();
	for (const line of log.split('\n')) {
		const m = FAILURE.exec(line);
		if (m) out.add(`[${m[1]}] ${m[2]} › ${m[3]}`);
	}
	return out;
}

/**
 * @param {{ reasons: Record<string, string>, suites: Record<string, { test: string, reason: string }[]> }} known
 * @param {string} label
 * @param {string} log
 */
export function check(known, label, log) {
	if (!log.split('\n').some((l) => SUMMARY.test(l))) {
		return { ok: false, lines: [`${label}: the suite did not run, see its log`] };
	}
	const failed = failures(log);
	const expected = new Map((known.suites[label] ?? []).map((k) => [k.test, known.reasons[k.reason] ?? k.reason]));
	const lines = [];
	let ok = true;
	for (const test of failed) {
		if (expected.has(test)) {
			lines.push(`${label}: known failure: ${test}\n    ${expected.get(test)}`);
		} else {
			ok = false;
			lines.push(`${label}: NEW FAILURE: ${test}`);
		}
	}
	for (const test of expected.keys()) {
		if (!failed.has(test)) {
			ok = false;
			lines.push(`${label}: now passes, remove it from known-failures.json: ${test}`);
		}
	}
	return { ok, lines };
}

if (process.argv[1] === import.meta.filename) {
	const [label, log_file] = process.argv.slice(2);
	const known = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, 'known-failures.json'), 'utf8'));
	const { ok, lines } = check(known, label, fs.readFileSync(log_file, 'utf8'));
	if (lines.length) console.log(lines.join('\n'));
	process.exit(ok ? 0 : 1);
}
