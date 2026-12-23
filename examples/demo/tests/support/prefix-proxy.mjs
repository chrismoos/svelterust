// Serves the app under /mounted and strips the prefix, like a platform that mounts apps under a
// path.
import http from 'node:http';

const port = Number(process.env.PROXY_PORT);
const target = Number(process.env.TARGET_PORT);
const prefix = '/mounted';

http
	.createServer((req, res) => {
		if (req.url === '/health') return res.end('ok');
		if (!req.url?.startsWith(prefix + '/') && req.url !== prefix) {
			res.statusCode = 404;
			return res.end('outside the mount');
		}
		const path = req.url.slice(prefix.length) || '/';
		const upstream = http.request(
			{ host: '127.0.0.1', port: target, path, method: req.method, headers: req.headers },
			(up) => {
				res.writeHead(up.statusCode ?? 502, up.headers);
				up.pipe(res);
			}
		);
		upstream.on('error', () => {
			res.statusCode = 502;
			res.end();
		});
		req.pipe(upstream);
	})
	.listen(port, '127.0.0.1');
