import assert from 'node:assert/strict';
import test from 'node:test';
import { check, failures } from './check.mjs';

const known = {
	reasons: { cdn: 'The CDN is not served by the binary.' },
	suites: { options: [{ test: '[chromium-build] test/paths.test.js › assets path › loads CSS', reason: 'cdn' }] }
};

const log = (/** @type {string[]} */ failed) =>
	[
		...failed.map((f, i) => `  ${i + 1}) ${f} ──────────`),
		`  ${failed.length} failed`,
		'  40 passed (3.1s)'
	].join('\n');

test('failure lines name the project, file and title without the line numbers', () => {
	assert.deepEqual(
		[...failures(log(['[chromium-build] › test/paths.test.js:63:2 › assets path › loads CSS']))],
		['[chromium-build] test/paths.test.js › assets path › loads CSS']
	);
});

test('a known failure passes the check and is reported with its reason', () => {
	const out = check(known, 'options', log(['[chromium-build] › test/paths.test.js:63:2 › assets path › loads CSS']));
	assert.equal(out.ok, true);
	assert.match(out.lines[0], /known failure: .*loads CSS\n {4}The CDN is not served by the binary\./);
});

test('any other failure fails the check', () => {
	const out = check(known, 'options', log([
		'[chromium-build] › test/paths.test.js:63:2 › assets path › loads CSS',
		'[chromium-build] › test/paths.test.js:70:2 › base path › serves /'
	]));
	assert.equal(out.ok, false);
	assert.ok(out.lines.some((l) => l.includes('NEW FAILURE: [chromium-build] test/paths.test.js › base path › serves /')));
});

test('a known failure that passes fails the check so its entry is removed', () => {
	const out = check(known, 'options', log([]));
	assert.equal(out.ok, false);
	assert.match(out.lines[0], /now passes, remove it/);
});

test('a suite that did not run is not mistaken for one that passed', () => {
	const out = check(known, 'options', 'Error: config not found');
	assert.equal(out.ok, false);
	assert.match(out.lines[0], /did not run/);
});
