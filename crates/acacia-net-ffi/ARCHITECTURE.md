# acacia-net-ffi

The C ABI that managed C# code uses for networking: `extern "C"` exports
over the `NetSession`, replication bridge and interest resources of
`acacia-net`, and the standalone session host for processes without a
runtime.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Exports session control, raw messages, script RPCs, the replication
  bridge, network identity, interest, input acknowledgement, clock, server
  start, the QUIC client starts and standalone sessions.
- Checks arguments, translates `acacia-net` errors to status codes, and
  copies values across the boundary. Holds no protocol, transport or
  replication logic; that lives in `acacia-net`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `Ffi*` value types, `net_status`, `AUTHENTICATED_ABI`, `FfiJoinTicketValidator`, the `domain_ffi_exports!` table |
| `session`, `messaging` | Stop, status, stats, bound endpoints, connections, disconnect; message registration, send, broadcast, the raw inbox |
| `replication`, `identity`, `interest` | The replication bridge; entity lookup, ownership and peer readiness; interest tracking and subscriptions |
| `script_rpc`, `input`, `clock` | Managed RPC sends; input acknowledgement; `FfiNetworkTime` |
| `server`, `authority`, `validator` | `acacia_net_server_start`; `start_authority`, shared by the server starts; `ManagedValidatorLease`, the managed join-ticket callback |
| `quic`, `src/quic/client.rs` | QUIC server starts and the development identity; the QUIC client starts |
| `standalone`, `src/standalone/teardown.rs` | `register`, the standalone session registry and its create and tick exports; destroy and bulk teardown |
| `support` | `with_net`, `with_replication_bridge`, the error mappings, the event flush |

## Key types

- `net_status`: codes for networking errors; argument errors use the
  engine `StatusCode`. The error buffer holds the error's own data, such
  as a transport's message, which C# puts in its typed `NetError`.
- `ManagedValidatorLease`: the `AuthHandler` a server start hands to the
  transport. It owns the right to call the C# validator.
- `StandaloneSession`: a private `App` with `NetPlugin`, installed as its
  creator thread's script world.

## Invariants and decisions

1. The export table in `src/lib.rs` lists every export except
   `acacia_net_quic_listen_authenticated` and
   `acacia_net_quic_host_authenticated`: managed code starts servers
   through `acacia_net_server_start`, and the ABI parity check rejects a
   retained export that managed code never binds.
   `the_export_table_covers_every_export_managed_code_binds` holds this.
2. No export takes a `NetSession` handle. Each one finds its resource in
   the world the engine bound to the calling thread
   (`acacia_scripting_core::ffi::world_ptr`).
3. `acacia_net_managed_validator_revoke` returns only after an in-flight
   validator call has left, so C# can free the callback's context.
4. `register` installs managed play hooks that count standalone sessions:
   managed play does not begin while one is active, and stopping it tears
   them down.
5. A standalone session is used and destroyed only on the thread that
   created it. Its handle is a registry id, never an address, and is not
   reused, so a stale handle is an error and never another session.

## Dependencies

- `acacia-net` (`script-bridge`), whose `engine` module holds the
  operations the exports need beyond its game API; `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-app`, `acacia-ecs`, `acacia-events`.
- Dependents: `acacia-runtime` (feature `acacia-networking`),
  `acacia-net-cdylib`.

## Features

- `quic`: the QUIC exports. The browser runtime leaves it out, because its
  wire transport is a managed WebSocket.
- `websocket`: WebSocket listeners in `acacia_net_server_start`. That
  export and the validator need either feature.

## Testing

- `src/tests/`: unit tests, with `ready_pair` as the fixture for a server
  and client past the replication handshake.
- `tests/integration/ffi.rs` calls the exports over a loopback `App`;
  `tests/managed_play_admission.rs` covers the managed play gate;
  `tests/clr_replication/` runs compiled C# scripts in CoreCLR. `build.rs`
  exports the `acacia_*` symbols of Linux test binaries for its P/Invokes.
- Steps: `breadth.acacia-net-ffi`, `net.ffi`, `net.managed-admission`,
  `net.clr-asset-replication` (runs
  `compiled_clr_asset_replication_preserves_initial_state_before_awake` by
  name), `net.websocket-only-sdk`, `fast.bindgen-consistency`,
  `fast.managed-native-ffi`, `net.managed-native-ffi`.

## Entry points

- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
- The `acacia_net_*` exports in `api/net.toml`, kept linked by
  `acacia-runtime` through `bindings/output/ffi_retain.rs` and by
  `acacia-net-cdylib` through `retain_domain_ffi_exports`.
