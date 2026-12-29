import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer, request } from 'node:http';
import { extname } from 'node:path';

const dist = new URL('../../crates/ui/dist/', import.meta.url);

// Chromium treats loopback as a trustworthy origin, including Secure cookies.
// Keep every Set-Cookie attribute and the app's custom client header intact.
export async function proxy(inspect, nativePort = 0) {
  const types = {
    '.js': 'text/javascript', '.wasm': 'application/wasm', '.html': 'text/html',
    '.css': 'text/css', '.woff2': 'font/woff2', '.png': 'image/png', '.svg': 'image/svg+xml',
  };
  const server = createServer(async (req, res) => {
    if (req.url.startsWith('/v1/')) {
      const upstream = request({
        host: '127.0.0.1', port: 8080, method: req.method, path: req.url, headers: req.headers,
        signal: AbortSignal.timeout(15000),
      }, reply => {
        res.writeHead(reply.statusCode, reply.headers);
        // Audit the response without exposing the HttpOnly transport header.
        const { 'set-cookie': cookies, ...headers } = reply.headers;
        const chunks = [];
        reply.on('data', chunk => chunks.push(chunk));
        reply.on('end', () => inspect(cookies || [], headers, Buffer.concat(chunks).toString()));
        reply.pipe(res);
      });
      upstream.on('error', () => {
        if (res.headersSent) res.destroy();
        else res.writeHead(502).end();
      });
      req.pipe(upstream);
      return;
    }
    if (nativePort) return res.writeHead(404).end();
    const path = req.url.split('?')[0].slice(1) || 'index.html';
    const type = types[extname(path)];
    if (!type || !/^[\w./-]+$/.test(path) || path.includes('..') || path.startsWith('/')) {
      res.writeHead(404).end();
      return;
    }
    try {
      const bytes = await readFile(new URL(path, dist));
      res.writeHead(200, { 'Content-Type': type }).end(bytes);
    } catch {
      res.writeHead(404).end();
    }
  });
  server.listen(nativePort, '127.0.0.1');
  await once(server, 'listening');
  return { origin: 'http://127.0.0.1:' + server.address().port + '/', close: () => server.close() };
}
