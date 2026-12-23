// Serves `/about` from `about.html`, as typical static hosts do.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const root = path.resolve(process.env.SITE_DIR ?? 'site');
const port = Number(process.env.STATIC_PORT);
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.json': 'application/json', '.txt': 'text/plain' };

http
	.createServer((req, res) => {
		const pathname = decodeURIComponent(new URL(req.url ?? '/', 'http://x').pathname);
		const candidates = [pathname, `${pathname}.html`, path.join(pathname, 'index.html')];
		for (const candidate of candidates) {
			const file = path.join(root, candidate);
			if (file.startsWith(root) && fs.existsSync(file) && fs.statSync(file).isFile()) {
				res.setHeader('content-type', types[path.extname(file)] ?? 'application/json');
				return fs.createReadStream(file).pipe(res);
			}
		}
		res.setHeader('content-type', 'text/html');
		fs.createReadStream(path.join(root, '200.html')).pipe(res);
	})
	.listen(port, '127.0.0.1');
