// Serves the fixture page next to the wasm-bindgen output in target/pkg.
// Usage: bun serve.ts [port]
import { join } from "node:path";

const root = import.meta.dir;
const port = Number(process.argv[2] ?? 4180);
const packageRoot = process.env.ACACIA_AUDIO_WEB_PKG ?? "target/pkg";
const types: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
};

Bun.serve({
  port,
  hostname: "127.0.0.1",
  async fetch(request) {
    let path = new URL(request.url).pathname;
    if (path === "/") path = "/index.html";
    if (path.includes("..")) return new Response("forbidden", { status: 403 });
    const local = path.startsWith("/pkg/") ? join(packageRoot, path.slice(5)) : path;
    const file = Bun.file(join(root, local));
    if (!(await file.exists())) return new Response("not found", { status: 404 });
    const type = types[path.slice(path.lastIndexOf("."))] ?? "application/octet-stream";
    return new Response(file, { headers: {
      "content-type": type,
      "cache-control": "no-store",
      "cross-origin-opener-policy": "same-origin",
      "cross-origin-embedder-policy": "require-corp",
    } });
  },
});
console.log(`http://127.0.0.1:${port}`);
