import fs from 'node:fs';

export function hostname() {
	if (globalThis.process?.env?.HOSTNAME) return globalThis.process.env.HOSTNAME;
	try {
		return String(fs.readFileSync('/etc/hostname', 'utf8')).trim() || 'localhost';
	} catch {
		return 'localhost';
	}
}

export function cpus() {
	return [];
}

export function loadavg() {
	return [0, 0, 0];
}

export function networkInterfaces() {
	return {};
}

export function totalmem() {
	return 0;
}

export function freemem() {
	return 0;
}

export function uptime() {
	return performance.now() / 1000;
}

export function machine() {
	return globalThis.process?.arch ?? 'unknown';
}
