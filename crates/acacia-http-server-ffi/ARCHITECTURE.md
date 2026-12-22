# acacia-http-server-ffi

The C ABI that managed C# code uses to run an HTTP server: `extern "C"`
exports over the `HttpServer` resource of `acacia-http-server`, and the
per-frame pump that hands queued requests to C#.

Package: `acacia-http-server`. Zone: runtime.

## Responsibilities

- Exports routes, start and stop, readiness, status, stats, the address
  the launch value `http.listen` holds, and the request cycle (probe,
  copy, complete, drain aborted). Holds no server logic; frames, queues,
  limits and the `http.listen` parser live in `acacia-http-server`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, `ACACIA_HTTP_SERVER_ABI`, `http_status`, the `#[repr(C)]` `Ffi*` mirrors, the `domain_ffi_exports!` table |
| `lifecycle`, `request` | The exports: pump callback, routes, start, stop, status, bound and launch address; probe, copy, complete, aborted drain |
| `response`, `support` | `decode_response_headers` (the `AHRS` frame); `with_server`, `launch_address`, `write_address`, `map_error`, `bounded_len`, `text_len` |
| `pump` | `ManagedHttpPump` and the `http_managed_pump` system in `EarlyUpdate` |

## Key types

- `http_status`: codes 200 to 212 for HTTP errors; argument errors use
  the engine `StatusCode`. `HttpPumpCallback`: the C# pump.

## Invariants and decisions

1. No pointer is read before its length passes a bound (`bounded_len`,
   `text_len`); `acacia_http_server_complete` takes its bounds from
   `completion_wire_limits`. The header frame is strict: magic, version,
   zero reserved bits, header count, no trailing bytes.
2. The pump runs the callback in the world's `ScriptDispatchScope`; a
   non-zero status becomes a script fatal and a panic is caught.
3. `register` installs the start admission through
   `enter_managed_play_service_start`, so a start is refused while managed
   play administration blocks service starts, and never races it.
4. `acacia_http_server_launch_address` reads the World's `LaunchValues`
   and needs no `HttpServer`; a length of 0 means the key is not set. C#
   imports it from `acacia_ffi`, the library that holds the World, not
   from `acacia_http_server`.

## Dependencies

- `acacia-http-server` (`script-bridge`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-app`,
  `acacia-ecs`. Dependents: `acacia-runtime` (feature
  `acacia-http-server`), `acacia-http-server-cdylib`.

## Testing

- `src/tests/response.rs`; `tests/integration/ffi.rs` (argument checks,
  the play gate, the pump, the launch address, the request frame) on the
  server's `crates/acacia-http-server/tests/integration/common/mod.rs`.
- Steps: `breadth.acacia-http-server-ffi`, `fast.bindgen-consistency`,
  `fast.managed-native-ffi`, `net.managed-native-ffi`.

## Entry points

- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
- The `acacia_http_server_*` exports in `api/http_server.toml`, kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
