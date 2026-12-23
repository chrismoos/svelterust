// Runs after the shared prelude, which defines `core` and `ops`.
'use strict';

{
	const load = (name) => core.loadExtScript(`ext:deno_web/${name}.js`);
	const url = load('00_url');
	const dom = load('01_dom_exception');
	const event = load('02_event');
	const timers = load('02_timers');
	const abort = load('03_abort_signal');
	const base64 = load('05_base64');
	const streams = load('06_streams');
	const encoding = load('08_text_encoding');
	const file = load('09_file');
	const performance = load('15_performance');
	const clone = load('02_structured_clone');
	const inspect = load('01_console');

	const define = (values) => {
		for (const [name, value] of Object.entries(values)) {
			Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: false });
		}
	};

	define({
		URL: url.URL,
		URLSearchParams: url.URLSearchParams,
		DOMException: dom.DOMException,
		Event: event.Event,
		EventTarget: event.EventTarget,
		CustomEvent: event.CustomEvent,
		ErrorEvent: event.ErrorEvent,
		MessageEvent: event.MessageEvent,
		PromiseRejectionEvent: event.PromiseRejectionEvent,
		reportError: event.reportError,
		setTimeout: timers.setTimeout,
		clearTimeout: timers.clearTimeout,
		setInterval: timers.setInterval,
		clearInterval: timers.clearInterval,
		AbortController: abort.AbortController,
		AbortSignal: abort.AbortSignal,
		atob: base64.atob,
		btoa: base64.btoa,
		ReadableStream: streams.ReadableStream,
		WritableStream: streams.WritableStream,
		TransformStream: streams.TransformStream,
		ByteLengthQueuingStrategy: streams.ByteLengthQueuingStrategy,
		CountQueuingStrategy: streams.CountQueuingStrategy,
		TextEncoder: encoding.TextEncoder,
		TextDecoder: encoding.TextDecoder,
		TextEncoderStream: encoding.TextEncoderStream,
		TextDecoderStream: encoding.TextDecoderStream,
		Blob: file.Blob,
		File: file.File,
		performance: performance.performance,
		Performance: performance.Performance,
		structuredClone: clone.structuredClone
	});
	event.saveGlobalThisReference(globalThis);
	event.setEventTargetData(globalThis);

	const format = (args) => inspect.inspectArgs(args, { colors: false });
	globalThis.__svelterust_format = format;
	const log = (level) => (...args) => ops.op_svelterust_log(level, format(args));
	define({
		console: {
			log: log('info'),
			info: log('info'),
			debug: log('debug'),
			warn: log('warn'),
			error: log('error'),
			trace: log('trace'),
			dir: (value) => ops.op_svelterust_log('info', inspect.inspect(value)),
			table: log('info'),
			assert: (condition, ...args) => {
				if (!condition) ops.op_svelterust_log('error', format(['Assertion failed', ...args]));
			},
			time() {},
			timeEnd() {},
			timeLog() {},
			group() {},
			groupEnd() {},
			count() {},
			countReset() {}
		}
	});

	const to_bytes = (data) =>
		data instanceof ArrayBuffer
			? new Uint8Array(data)
			: new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
	const subtle = {
		async digest(algorithm, data) {
			const name = typeof algorithm === 'string' ? algorithm : algorithm?.name;
			return ops.op_svelterust_digest(String(name), to_bytes(data)).buffer;
		}
	};
	define({
		crypto: {
			subtle,
			getRandomValues(array) {
				ops.op_svelterust_fill_random(to_bytes(array));
				return array;
			},
			randomUUID() {
				const b = this.getRandomValues(new Uint8Array(16));
				b[6] = (b[6] & 0x0f) | 0x40;
				b[8] = (b[8] & 0x3f) | 0x80;
				const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
				return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
			}
		}
	});

	// SvelteKit's own fetch handles requests to the app.
	define({
		async fetch(input, init) {
			const request = new Request(input, init);
			const body = request.body ? new Uint8Array(await request.arrayBuffer()) : null;
			const headers = [];
			request.headers.forEach((value, name) => headers.push([name, value]));
			const reply = await ops.op_svelterust_network_fetch(
				{ url: request.url, method: request.method, headers },
				body
			);
			if (reply.error) throw new TypeError(`fetch failed: ${reply.error}`);
			const response = new Response(reply.status === 204 || reply.status === 304 ? null : reply.body, {
				status: reply.status,
				headers: reply.headers
			});
			Object.defineProperty(response, 'url', { value: request.url });
			return response;
		}
	});

	const [platform, arch, pid, cwd] = ops.op_svelterust_process_info();
	const started = performance.performance.now();
	define({
		process: {
			env: { ...globalThis.__svelterust_env },
			argv: ['svelterust'],
			execArgv: [],
			argv0: 'svelterust',
			execPath: '',
			pid,
			ppid: 0,
			platform,
			arch,
			title: 'svelterust',
			version: 'v22.0.0',
			versions: { node: '22.0.0', v8: 'svelterust' },
			release: { name: 'node' },
			cwd: () => cwd,
			exit(code) {
				throw new Error(`process.exit(${code ?? ''}) is not available in the svelterust engine`);
			},
			hrtime: Object.assign(
				(previous) => {
					const ns = Math.round((performance.performance.now() - started) * 1e6);
					const now = [Math.floor(ns / 1e9), ns % 1e9];
					if (!previous) return now;
					const diff = (now[0] - previous[0]) * 1e9 + (now[1] - previous[1]);
					return [Math.floor(diff / 1e9), diff % 1e9];
				},
				{ bigint: () => BigInt(Math.round((performance.performance.now() - started) * 1e6)) }
			)
		}
	});
}
