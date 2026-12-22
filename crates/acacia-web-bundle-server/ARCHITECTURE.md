# acacia-web-bundle-server

Serves a built web bundle to browsers on this computer: one directory on
127.0.0.1, with the headers a page needs to be cross-origin isolated, and
with routes its owner adds in front of the files.

Package: none. Zone: tooling.

## Responsibilities

- Owns the HTTP of a local bundle server: reading a request, its limits,
  finding a file, content types, response headers, and the threads and
  sockets behind them.
- Knows nothing of what the routes mean. A test session, an inspect relay
  or a WebSocket handshake is its owner's, behind `WebBundleRoutes`.
- Starts no browser and builds no bundle.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | The public names |
| `server` | `WebBundleServer`, its options and errors, the accept loop, open connections |
| `routes` | `WebBundleRoutes` and `ReplayStream` |
| `request` | Reads a request head and body within the limits |
| `files` | Turns a request path into a file of the bundle, and content types |
| `response` | `WebBundleResponse`, the shared headers, sending |

## Key types

- `WebBundleServer`: runs from `start` until `stop` or drop. `address` and
  `url` name the port it got.
- `WebBundleServerOptions`: the port, the HTML added to the end of the root
  `index.html`, and the routes.
- `WebBundleRoutes`: `answer` gives a response or passes the request on to
  the files; `upgrade` takes a connection that asks for a WebSocket or gives
  it back. Both pass everything on unless written.
- `ReplayStream`: the stream an upgrade gets. It first gives again what the
  server read, so a WebSocket library sees the handshake from its start.

## Flow

1. The accept thread registers each connection and gives it a thread.
2. The connection's thread reads the head. A `GET` with
   `Upgrade: websocket` goes to `WebBundleRoutes::upgrade` first.
3. It reads the body and offers the request to `WebBundleRoutes::answer`.
4. A `GET` or `HEAD` no route answers is looked up in the bundle; any other
   method is 405.
5. It sends the response, ends its side, and waits for the client to close.

## Invariants and decisions

1. The server binds 127.0.0.1 only. The files it serves are canonical paths
   inside the canonical root, so neither `..`, encoded or not, nor a symlink
   leads out of it: that is 403.
2. Every connection has its own thread, since routes may hold a request and
   several pages share a server. Nothing a connection does ends the server,
   a route that panics included.
3. `stop` returns once every thread is gone. It closes the socket of each
   open connection, so an unfinished request ends then, not at its timeout;
   a route that waits must return by itself.
4. A connection belongs to the routes from the moment they are offered it.
   The server registers it again only if they refuse it.
5. Limits, each inclusive: 8192 bytes of request line (414), 64 KiB of head
   (431), 16 MiB of body (413). Reads and writes time out after 5 s.
6. Every response, errors included, has the same headers, and closes the
   connection. `HEAD` gets the headers of `GET`.
7. A body needs a `Content-Length`; `Transfer-Encoding` is 400.

## Dependencies

- No workspace crate. `thiserror`; `tempfile` in tests.
- Dependents: `acacia-run`, whose routes are the inspect relay;
  `acacia-test-runner`, whose routes carry a test session to the page and
  back; as a dev-dependency, `acacia-audio`, `acacia-browser-test-support`
  and `acacia-cli`, whose browser tests serve files only.

## Testing

- `tests/integration` drives the public API over real sockets: `files`
  (paths, content types, headers), `requests` (limits, malformed and partial
  requests), `routes` (answers and upgrades), `lifetime` (start, stop, errors,
  concurrency).
- Steps: `breadth.acacia-web-bundle-server`.

## Entry points

- `WebBundleServer::start`, called by `acacia-run`'s Web run, by
  `acacia-test-runner`'s browser session and by the browser tests.
