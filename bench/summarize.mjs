// Usage: node summarize.mjs <config> <page> <oha json> <rss samples in KiB>
import fs from 'node:fs';

const KIB_PER_MIB = 1024;
const MS_PER_S = 1000;

const [config, page, json, rss] = process.argv.slice(2);
const r = JSON.parse(fs.readFileSync(json, 'utf8'));
const peak = Math.max(0, ...fs.readFileSync(rss, 'utf8').split('\n').map(Number).filter(Number.isFinite));
const statuses = Object.keys(r.statusCodeDistribution).join(',');
console.log(
	[
		config.padEnd(9),
		page.padEnd(9),
		`${r.summary.requestsPerSec.toFixed(0)} rps`.padStart(11),
		`p50 ${(r.latencyPercentiles.p50 * MS_PER_S).toFixed(2)}ms`,
		`p99 ${(r.latencyPercentiles.p99 * MS_PER_S).toFixed(2)}ms`,
		`peak ${(peak / KIB_PER_MIB).toFixed(0)}MB`,
		`status ${statuses}`
	].join('  ')
);
