# acacia-browser-test-support

Test helpers that drive one headless, pinned Chrome for Testing over the
DevTools protocol, and a loopback file server that makes a page
cross-origin isolated. Web audio, video and server-image tests use it.

Package: none. Zone: dev.

## Responsibilities

- Launches the browser `acacia-chrome-for-testing` locates, in a fresh
  temporary profile, with that crate's credential-isolation and hardware
  WebGPU flags, and drives one page: navigate, evaluate, wait, click,
  screenshot, console and error capture.
- Serves fixture directories that need cross-origin isolation, with the
  COOP and COEP headers on every response.
- Re-exports all of `acacia-chrome-for-testing`, so a test needs one
  import for the pin, `Missing` and `chrome_for_testing`.
- Panics on failure, naming what failed, as a test helper.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `Browser`, `Launch` and the page operations |
| `chrome` | Spawns the process with its flags, reads `DevToolsActivePort`, kills it on drop |
| `connection` | The WebSocket DevTools client: numbered commands on the page session, load tracking, console, exceptions and a protocol log |
| `serve` | `serve_isolated` and `IsolatedServer` |

## Key types

- `Browser`: one browser and one attached page at 800 by 600. `navigate`
  returns after the document's load event; `wait_for` polls an expression
  until it is truthy; `click` sends real mouse input, which gives the page
  a user activation.
- `Launch`: extra flags, an init script run before each document's own,
  whether to accept invalid certificates, and the folder for failure
  evidence.
- `IsolatedServer`: one directory on a free loopback port, GET and HEAD
  only, `index.html` for directories, no caching; dropping it stops it.

## Invariants and decisions

1. No browser process outlives its `Browser`: drop sends `Browser.close`,
   waits, then kills the child.
2. A `Browser` dropped while its thread panics writes `console.log`,
   `errors.log`, `protocol.log` and `failed.png` to `Launch::evidence`.
3. Every launch passes `CREDENTIAL_ISOLATION_ARGS` and
   `HARDWARE_WEBGPU_ARGS` whole. An extra flag with the same name merges
   its comma-separated values into theirs (`--enable-features`), so a test
   cannot drop one by accident.
4. The server answers only files inside its root; encoded traversal is
   rejected.

## Dependencies

- `acacia-chrome-for-testing`; `tungstenite`, `base64`, `serde_json`,
  `tempfile`.
- Dependents (dev-dependencies): `acacia-audio`, `acacia-audio-event`,
  `acacia-audio-device`, `acacia-audio-mixer`, `acacia-video-fixtures` and
  `acacia-cli` (the server-image browser tests).

## Testing

- `src/tests/lib.rs` checks the launch flags; `src/tests/serve.rs` the
  server's headers, MIME table, index and traversal handling.
- `tests/integration/`: `smoke` drives a served page and checks that no
  Chrome process remains; `navigate` checks that navigation waits for the
  load event. Both return early when `chrome_for_testing` reports
  `NotConfigured`.
- Steps: `breadth.acacia-browser-test-support`, which needs
  `chrome-for-testing` (`Row::needs` in
  `crates/acacia-dev-catalog/src/rows.rs`).

## Entry points

- `Browser::launch` with a `Launch`, after `chrome_for_testing`;
  `serve_isolated`.
