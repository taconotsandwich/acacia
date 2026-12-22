# acacia-http-server

An embedded HTTP/1 and HTTP/2 server for a game or dedicated server: a
`HttpServer` resource that accepts requests on its own thread, queues them
for the engine thread, and sends back the responses the game writes.

Package: `acacia-http-server`. Zone: runtime.

## Responsibilities

- Owns routing, request and response limits, admission and backpressure,
  the hyper transport, graceful shutdown, the built-in health and metrics
  endpoints, and the binary request frame scripts read.
- Reads the launch value `http.listen` into `HttpServerOptions` and
  publishes the address a server bound as `http.bound`.
- Runs no handler: a request waits in a queue until the engine side
  claims it and calls `complete`, or until its deadline.
- Holds no C ABI; `acacia-http-server-ffi` exposes it to C#.

## Layout

| Module | Responsibility |
|---|---|
| `config` | `HttpLimits`, `HttpServerOptions` and their validation; `from_launch` and the one parser of `http.listen` |
| `error` | `HttpServerError` |
| `route` | `RouteId`, `ExecutionKind`, `RouteParam`; the route table, templates, specificity order, percent-decoding, reserved paths |
| `server` | `HttpHeaders`, `ServerHttpRequest`, `HttpResponse`, status and stats types, `HttpPlugin`, the `publish_bound_address` system |
| `engine` | C ABI wire-frame bridge helpers (`request_probe`, `copy_next_request`, `drain_aborted_requests`, `completion_wire_limits`), `launch_address`, and `HttpHeaders` conversions |
| `src/server/lifecycle.rs` | `HttpServer`: routes, start, stop, readiness, fatal error, the request cycle; `install_start_admission` |
| `src/server/bridge.rs` | `RunShared`: per-run queue, responders, abort queue, admission counters, ingress byte budget |
| `src/server/transport.rs` | The tokio runtime and hyper service: limits, routing, enqueue, deadline, graceful shutdown |
| `src/server/response.rs` | Built-in endpoints, Prometheus-format metrics, response validation |
| `wire` | The request frame (`AHRQ`) and the response header frame magic (`AHRS`) |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `HttpServer`: a cloneable handle and ECS resource. Routes change only
  while it is `Stopped`; each `start` snapshots them into a `RunShared`
  tagged with a fresh generation.
- `ServerHttpRequest`: one queued request with its generation, request id,
  route, `ExecutionKind`, method, target, headers, params and body.
  `remaining_time` is what is left of its deadline.
- `HttpResponse`: status, headers and body, checked against the limits
  before it is sent.
- `HttpStartAdmission`: a process-wide hook, set once with
  `install_start_admission`, that every `start` must pass.

## Flow

1. `start` validates the config, passes the admission, binds a
   `std` listener, and spawns the thread `acacia-http-server-<generation>`,
   which runs a two-worker tokio runtime with a hyper auto (HTTP/1 and
   HTTP/2) builder. It waits up to two seconds for the runtime to report.
2. Per request: decode the path; answer `/health/live`, `/health/ready`
   and `/metrics` directly; refuse while draining (503); admit under
   `max_concurrent_requests`; check target, header and body limits;
   resolve the route (405 with `Allow`, or 404); reserve body bytes under
   `max_pending_bytes`; read the body; enqueue.
3. The engine side takes the head of the queue with `try_next_request`,
   or `engine::request_probe` and `engine::copy_next_request` for the
   encoded frame, which claims it; then calls `complete` with the
   generation and request id.
4. The connection task waits until the deadline (504 after it). When it
   ends without a response, by timeout or disconnect, the request is
   cancelled; a claimed one is reported once through
   `engine::drain_aborted_requests`.
5. In `EarlyUpdate`, `publish_bound_address` publishes `http.bound` when
   the running server's generation is not the one it published last.
6. `begin_stop` or `stop` stops accepting, waits up to `shutdown_grace`,
   then answers every open request with 503.

## Invariants and decisions

1. Generations make completions safe across restarts: `complete` for
   another generation or an unclaimed request is `StaleCompletion`, and
   `copy_next_request` for any request but the queue head is
   `RequestChanged`.
2. Every queue is bounded. Claiming reserves a slot in the abort queue,
   bounded by `max_pending_requests`, so an abort notice is never dropped;
   when the engine does not drain them, claims fail with `Backpressure`.
3. Routes are ordered by specificity (a literal segment counts 1000, a
   parameter 1), then by id. Re-registering an identical route
   returns its id; the same method and shape otherwise is
   `DuplicateRoute`.
4. The reserved paths are compared after percent-decoding, so no route
   can take or shadow them (`ReservedRoute`); an encoded `/` is refused.
5. `/health/live` is always 200; `/health/ready` is 200 only while
   accepting and after `set_ready`. These bypass request admission.
6. `validate` refuses zero limits, a zero timeout or grace, more
   connections than the tokio semaphore allows, and framed limits that do
   not fit a `u32`, so the wire frames cannot overflow.
7. `HttpPlugin` refuses a second `HttpServer` in one World and adds the
   `http-server` shutdown hook, which stops a running server.
8. No launch key starts a server. `from_launch` only fills options, and an
   error names the key and never the value, which can be a secret.
9. `http.bound` is published by a system because `start` has no World and
   both Rust and C# call it. The update phases run on a server that draws
   nothing. A World without `LaunchValues` publishes nothing.

## Dependencies

- `acacia-app` and `acacia-ecs`; `hyper`, `hyper-util`, `http`,
  `http-body-util`, `bytes` and `tokio` for the transport.
- Dependents: `acacia-http-server-ffi`; `acacia-runtime` (feature
  `acacia-http-server`), which adds `HttpPlugin` in
  `crates/acacia-runtime/src/plugins/base/domain.rs` and turns
  `fatal_error` into a server loop error; `acacia`, which re-exports its
  script module as `http`.

## Features

- `script-bridge`: adds `engine::completion_wire_limits`, the per-request
  bounds the C ABI checks before reading response buffers. Turned on by
  `acacia-http-server-ffi` and by `acacia-runtime`.

## Testing

- `src/tests/` covers routes, the bridge, responses, options read from
  launch values, and `http.bound` across a restart.
- `tests/integration/http_server.rs` drives real sockets: limits,
  timeouts and aborts, restarts with stale completions, graceful stop,
  connection ceilings. `tests/integration/common/mod.rs` is shared with
  `acacia-http-server-ffi`.
- Steps: `breadth.acacia-http-server`,
  `isolation.runtime-server-product-check`.

## Entry points

- `HttpPlugin`, and `HttpServer` taken from the World.
- `HttpServerOptions::from_launch`, twin of C# `FromLaunch`.
- `install_start_admission`, called by `acacia-http-server-ffi`.
- `script`: opt-in script surface re-exporting `HttpServer`, `HttpServerOptions`, `HttpLimits`, `HttpServerError`, `HttpHeaders`, `HttpServerState`, `HttpServerStatus`, `HttpStartInfo`, `HttpStats`, `RouteId`, `RouteParam`, `ServerHttpRequest`, `HttpResponse`, `ExecutionKind`, and `http`'s `Method` and `StatusCode`.
