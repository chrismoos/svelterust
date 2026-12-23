import { describe, expect, test } from 'vitest';
import { Blob, File, FormData, Headers, Request, Response, create_fetch } from '../src/kit/web.js';
import { ReadableStream } from 'web-streams-polyfill';

const encoder = new TextEncoder();

describe('Response', () => {
	test('a stream body is read back chunk by chunk and as text', async () => {
		const parts = ['a', 'b', 'c'];
		const stream = new ReadableStream({
			pull(controller) {
				const next = parts.shift();
				if (next) controller.enqueue(encoder.encode(next));
				else controller.close();
			}
		});
		const response = new Response(stream);
		expect(response.body).toBe(stream);
		expect(await response.text()).toBe('abc');
		expect(response.bodyUsed).toBe(true);
		await expect(response.text()).rejects.toThrow(TypeError);
	});

	test('string bodies get a text content type and a body stream', async () => {
		const response = new Response('hi', { status: 201 });
		expect(response.headers.get('content-type')).toBe('text/plain;charset=UTF-8');
		expect(response.body).not.toBeNull();
		expect(response.status).toBe(201);
		expect(response.ok).toBe(true);
	});

	test('clone tees the body so both copies read it', async () => {
		const response = new Response('twice');
		const copy = response.clone();
		expect(await copy.text()).toBe('twice');
		expect(await response.text()).toBe('twice');
	});

	test('null body statuses refuse a body and have none', () => {
		expect(() => new Response('x', { status: 204 })).toThrow(TypeError);
		expect(new Response(null, { status: 204 }).body).toBeNull();
	});

	test('json and redirect follow the static helpers of the spec', async () => {
		const json = Response.json({ a: 1 }, { status: 400 });
		expect(json.headers.get('content-type')).toBe('application/json');
		expect(await json.json()).toEqual({ a: 1 });
		const redirect = Response.redirect('http://example.com/x', 303);
		expect(redirect.status).toBe(303);
		expect(redirect.headers.get('location')).toBe('http://example.com/x');
		expect(() => Response.redirect('http://example.com/', 200)).toThrow(RangeError);
	});
});

describe('Request', () => {
	test('url-encoded bodies parse into FormData', async () => {
		const request = new Request('http://localhost/form', {
			method: 'post',
			headers: { 'content-type': 'application/x-www-form-urlencoded' },
			body: 'a=1&b=two+words&a=3'
		});
		expect(request.method).toBe('POST');
		const form = await request.formData();
		expect(form.getAll('a')).toEqual(['1', '3']);
		expect(form.get('b')).toBe('two words');
	});

	test('multipart bodies keep file bytes, names and types', async () => {
		const bytes = new Uint8Array([0, 255, 13, 10, 45, 45, 1]);
		const form = new FormData();
		form.append('title', 'line one\nline two');
		form.append('file', new File([bytes], 'data.bin', { type: 'application/x-test' }));
		const request = new Request('http://localhost/upload', { method: 'POST', body: form });
		expect(request.headers.get('content-type')).toMatch(/^multipart\/form-data; boundary=/);
		const back = await request.formData();
		expect(back.get('title')).toBe('line one\r\nline two');
		const file = /** @type {File} */ (back.get('file'));
		expect(file).toBeInstanceOf(File);
		expect(file.name).toBe('data.bin');
		expect(file.type).toBe('application/x-test');
		expect([...(await file.bytes())]).toEqual([...bytes]);
	});

	test('GET and HEAD requests cannot carry a body', () => {
		expect(() => new Request('http://localhost/', { body: 'x' })).toThrow(TypeError);
	});

	test('a request built from another keeps its method, headers and body', async () => {
		const original = new Request('http://localhost/a', { method: 'PUT', body: 'payload', headers: { x: '1' } });
		const copy = new Request(original);
		expect(copy.method).toBe('PUT');
		expect(copy.headers.get('x')).toBe('1');
		expect(await copy.text()).toBe('payload');
	});
});

describe('Headers', () => {
	test('names are case-insensitive, values combine, set-cookie stays separate', () => {
		const headers = new Headers({ 'X-A': '1' });
		headers.append('x-a', '2');
		headers.append('Set-Cookie', 'a=1');
		headers.append('set-cookie', 'b=2');
		expect(headers.get('X-A')).toBe('1, 2');
		expect(headers.getSetCookie()).toEqual(['a=1', 'b=2']);
		expect([...headers]).toEqual([
			['set-cookie', 'a=1'],
			['set-cookie', 'b=2'],
			['x-a', '1, 2']
		]);
	});

	test('invalid names and values throw', () => {
		const headers = new Headers();
		expect(() => headers.set('bad name', 'x')).toThrow(TypeError);
		expect(() => headers.set('x', 'a\r\nb')).toThrow(TypeError);
	});
});

describe('Blob and FormData', () => {
	test('blobs slice and report their size and type', async () => {
		const blob = new Blob(['hello ', new Blob(['world'])], { type: 'Text/Plain' });
		expect(blob.size).toBe(11);
		expect(blob.type).toBe('text/plain');
		expect(await blob.slice(6).text()).toBe('world');
	});

	test('set replaces every entry with the name at the first position', () => {
		const form = new FormData();
		form.append('a', '1');
		form.append('b', '2');
		form.append('a', '3');
		form.set('a', '4');
		expect([...form]).toEqual([
			['a', '4'],
			['b', '2']
		]);
	});
});

describe('create_fetch', () => {
	test('wraps a native fetch with these classes and keeps every set-cookie', async () => {
		/** @type {any} */
		let seen;
		const fetch = create_fetch(async (url, init) => {
			seen = { url, init };
			const headers = new Headers([
				['content-type', 'text/plain'],
				['set-cookie', 'a=1'],
				['set-cookie', 'b=2']
			]);
			return {
				status: 200,
				statusText: 'OK',
				url,
				redirected: false,
				headers,
				arrayBuffer: async () => encoder.encode('remote').buffer
			};
		});
		const response = await fetch('http://example.com/x', { method: 'POST', body: 'in' });
		expect(seen.url).toBe('http://example.com/x');
		expect(new TextDecoder().decode(seen.init.body)).toBe('in');
		expect(response).toBeInstanceOf(Response);
		expect(response.url).toBe('http://example.com/x');
		expect(response.headers.getSetCookie()).toEqual(['a=1', 'b=2']);
		expect(await response.text()).toBe('remote');
	});
});
