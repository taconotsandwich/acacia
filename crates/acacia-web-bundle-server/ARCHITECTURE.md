# acacia-web-bundle-server

Serves a built web bundle to browsers on this computer: one directory on
127.0.0.1, with the headers a page needs to be cross-origin isolated, and
with routes its owner adds in front of the files. Beside the server it has
two parts for owners that run pages: a headless browser, and what pages
write to their consoles.

Package: none. Zone: tooling.

## Responsibilities

- Owns the HTTP of a local bundle server: reading a request, its limits,
  finding a file, content types, response headers, and the threads and
  sockets behind them.
- Knows nothing of what its owner's routes mean. A test session, an inspect
  relay or a WebSocket handshake is its owner's, behind `WebBundleRoutes`.
- Owns starting and ending the headless browser that tools run pages in, and
  reading the console of a page. The server uses neither: an owner opens the
  browser itself, and a page's console is read only where the owner adds the
  script and the routes.
- Opens no page in a window and builds no bundle.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | The public names |
| `server` | `WebBundleServer`, its options and errors, the accept loop, open connections |
| `routes` | `WebBundleRoutes` and `ReplayStream` |
| `request` | Reads a request head and body within the limits |
| `files` | Turns a request path into a file of the bundle, and content types |
| `response` | `WebBundleResponse`, the shared headers, sending |
| `browser` | `HeadlessBrowser`: Chrome for Testing without a window on one page, its command line, its profile and its end |
| `console` | `PageConsole`: the script a page loads (`console.js`), the routes that take its lines, and the lines that wait for the owner |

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
- `HeadlessBrowser`: `locate` finds the pinned executable, `open` starts it on
  a page, `exit_status` tells whether it ended by itself, and `close` or a
  drop ends it.
- `PageConsole`: `WebBundleRoutes` made for the names of its pages, and the
  `SCRIPT_TAG` for the index. A page finds its name in the query parameter
  the owner chose. `take` gives the lines of one page as a
  `PageConsoleOutput`, each with a `PageConsoleLevel`.

## Flow

1. The accept thread registers each connection and gives it a thread.
2. The connection's thread reads the head. A `GET` with
   `Upgrade: websocket` goes to `WebBundleRoutes::upgrade` first.
3. It reads the body and offers the request to `WebBundleRoutes::answer`.
4. A `GET` or `HEAD` no route answers is looked up in the bundle; any other
   method is 405.
5. It sends the response, ends its side, and waits for the client to close.

With a `PageConsole`, the page loads `/__acacia/console.js` ahead of its own
modules. The script wraps the console methods and posts what they are given,
in order, to `/__acacia/console/<name>`, where it waits to be taken. It posts
the text of `#acacia-error` there too, in which a game that fails shows why.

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
8. Every headless browser is a process of its own in a `ProcessContainment`,
   with a profile that is empty at its start and removed with it. `close`
   returns once none of its processes runs, or tells what stayed after
   2 s; a helper that has ended and waits to be reaped is not waited for,
   as `ProcessContainment::is_empty` answers. A browser that ended by
   itself takes its helpers with it.
9. No error of a headless browser names the page it was to open: the query
   can hold secrets.
10. A name keeps the lines of pages apart. It proves nothing: whatever
    reaches the server can post under any name the console was made for.
11. At most 16 MiB of text of each page waits to be taken. The first line
    without room and all after it are dropped until then, and `truncated`
    says so. A post over the body limit is refused, and its lines are lost.

## Dependencies

- `acacia-chrome-for-testing` (the pinned executable and its flags) and
  `acacia-process-supervisor` (`ProcessContainment`); `serde` and
  `serde_json` for the posted lines, `tempfile` for the profile,
  `thiserror`.
- No CI tool may reach this crate: `ci_tools_do_not_link_engine_crates` in
  `acacia-dev-policy` lists the workspace crates those link.
- Dependents: `acacia-run`, whose routes are the inspect relay of a Web run
  and the page console of a plan, whose headless pages it opens;
  `acacia-test-runner`, whose routes carry a test session to its headless
  page and back; as a dev-dependency, `acacia-audio`,
  `acacia-browser-test-support` and `acacia-cli`, whose browser tests serve
  files only.

## Testing

- `tests/integration` drives the public API over real sockets: `files`
  (paths, content types, headers), `requests` (limits, malformed and partial
  requests), `routes` (answers and upgrades), `lifetime` (start, stop, errors,
  concurrency), `console` (the script, names, levels and the bound), `browser`
  (arguments, profiles and ends, with a script that stands in for Chrome).
- `src/tests/browser.rs` covers the command line and the wait for the
  processes: a helper the kill ended that nobody has reaped, and one that
  still runs, which is a helper of a browser that ended by itself since a
  kill leaves none running. `acacia-test-runner`'s tests run `console.js` in node, which
  this crate's step does not have.
- Steps: `breadth.acacia-web-bundle-server`.

## Entry points

- `WebBundleServer::start`, called by `acacia-run`'s Web and plan runs, by
  `acacia-test-runner`'s browser session and by the browser tests.
- `HeadlessBrowser::open` and `PageConsole::new`, called by `acacia-run`'s
  plan runs and by `acacia-test-runner`'s browser session.
