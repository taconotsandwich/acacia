# acacia-net

The engine's networking: a world-owned `NetSession` over QUIC,
WebSocket or in-memory transports, typed messages, the game-layer modules
for replication, prediction, interpolation, interest, authority and RPCs,
and the C ABI that managed C# code uses.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Owns the network driver, the connection lifecycle, channels, the frame
  codec, connection authentication and ACJT join tickets.
- Mirrors ECS state between server and clients on two paths: the typed
  Rust path (`ReplicationPlugin`, `#[derive(Replicated)]`) and the ECS-IR
  path that scripts use (`EcsIrReplicationPlugin`).
- Exposes the `acacia_net_*` C exports in `ffi` (feature `script-bridge`);
  `acacia-net-cdylib` ships them as a shared library.
- Leaves anti-cheat to games. Default validators catch obvious violations.

## Layout

| Module | Responsibility |
|---|---|
| `src/core/net.rs`, `src/core/net/` | `NetSession`, `ConnectionId`, `NetEvent`, `SessionRole`, `SessionState`, `SessionGeneration` |
| `src/core/plugin.rs` | `NetPlugin`: per-type senders and inboxes; installs `net_drain` and `net_flush` |
| `src/core/runtime.rs`, `src/core/runtime/` | The network driver and its bounded command, inbox and event queues |
| `src/core/transport/` | `TransportConfig`, `NetworkListener`, `ServerListeners`, `WebSocketServerSecurity`, QUIC, WebSocket, loopback |
| `codec`, `message`, `channel`, `sender` | `FrameHeader`, `ReplicationCodecError`, and postcard payloads; `MessageTypeId`, `NetMessage`, `NetInbox`; `ChannelKind`; `Sender` |
| `src/core/auth.rs`, `join_ticket` | `AuthHandler`, `NetworkCredentials`; ACJT tickets (HMAC-SHA256, replay cache) |
| `authority` | `NetworkOwner`, `NetworkAuthorityScope`, `NetworkValidator`, `AuthorityPlugin` (`net_validate`) |
| `interest` | `InterestPlugin`, `InterestTracker`: spatial-grid relevancy and per-client spawn and despawn (`net_interest`) |
| `replication` | The typed path: `ReplicatedTypeId`, ticks, acks, `ReplicationPlugin` (`net_sync`), `ReplicationApplied` |
| `ecs_ir_server`, `ecs_ir_client`, `ecs_ir_wire`, `ecs_ir_runtime` | The ECS-IR path: server emission, client apply, wire types, the plugin |
| `src/replication/bridge.rs`, `native_transport` | `ReplicationBridgeSession` (bounded batch leases) and the native carrier of its batches |
| `interpolation` | `SnapshotBuffer`, `RenderClock`, `InterpolationPlugin` (`net_interp`), `InterpolationIngestError` |
| `prediction` | `PredictionPlugin`, `ServerPredictionPlugin`, `PredictionReplicationBridge` |
| `core::wire`, `core::net_serializable` | NetWire payloads, RPC shapes, per-payload entity mappings and recursion depth |
| `rpc` | `RpcPlugin`, `RpcTarget`, `send_rpc`, owner checks, script RPCs |
| `ffi` | The C ABI: session, messaging, ECS-IR bridge, interest, authority, clock, a standalone host |
| `inspection`, `plugins` | The `acacia.net` inspection provider, which `NetPlugin` registers; `AllPlugins` |
| `src/engine.rs`, `src/__private.rs`, `src/script.rs` | Cross-crate engine plumbing (`NetMessageEngine`, `ReplicatedEngine`, raw/status helpers), derive expansion targets, and closed script API |

## Key types

- `NetSession`: the World's session resource. `start_client`,
  `start_server`, `start_host` and `stop` drive it; each start advances
  `SessionGeneration` (private counter, read via `value`).
- `NetPlugin`: the builder. `transport`, `auth`, `same_thread`, and
  `send`, `recv` or `bidir` per message type.
- `NetMessage`, `MessageTypeId`: a NetWire payload sealed by `engine::NetMessageEngine`
  and its id (private field), xxh64 of module path and name (`from_path`)
  or C# type name (`from_type_name`), with `from_raw_unchecked` and `value`.
- `NetInbox<T>` and `Sender<T>`: the per-type receive resource and the
  cloneable send handle, which encodes on the engine thread.
- `ChannelKind`: `ReliableOrdered`, `ReliableUnordered`, `Unreliable`.
  Ordering holds per message type only; RPCs ride `ReliableOrdered`.
- `QuicClientTrust`: WebPKI roots, custom roots or a pinned certificate.
  `JoinTicketIssuer` and `JoinTicketAuthenticator` handle ACJT tickets.

## Flow

1. `EarlyUpdate`: `net_drain` pumps the driver, fills the inboxes and
   sends `NetEvent`s. Sets ordered after it take acks and disconnects; on
   the ECS-IR path `net_replication_transport_receive` feeds the bridge
   and `net_replication_apply` applies the batches.
2. `FixedUpdate` and `Update`: `net_predict` steps predicted state; a
   client applies replication in `net_sync`, ordered before `net_interp`.
3. `LateUpdate`: `net_validate` and `net_interest` run before `net_sync`
   (server emission, client acks); `net_replication_emit` and
   `net_replication_transport_send` follow `net_interest`.
4. `net_flush` runs last in `LateUpdate` and pumps the driver, so this
   frame's sends reach the wire.

## Invariants and decisions

1. Order comes from named sets and `configure_set_order` edges, not from
   plugin add order. `AllPlugins` is a convenience group.
2. One `NetSession` per World: a second `NetPlugin` panics.
3. The driver is inert until a start builds an endpoint; `NetPlugin`
   opens no socket, and an unconfigured transport fails closed.
   `same_thread` pumps the driver inside `net_drain`.
4. Every queue is bounded: 4096 commands within a 64 MiB byte budget,
   1024 records per typed inbox, `ENGINE_EVENT_QUEUE_CAPACITY` events,
   and the `MAX_REPLICATION_BRIDGE_BATCHES` family. A payload is at most
   `MAX_APPLICATION_PAYLOAD_BYTES`.
5. Ids hash names (xxh64), never `TypeId`, so peers built apart and C#
   compute the same message and replicated type ids.
6. Each `NetInbox<T>` has one consumer. Replication drains its inbox and
   republishes into `ReplicationApplied`, which interpolation and the
   prediction bridge read and `LateUpdate` clears.
7. Replication, interest and authority drop per-connection state on
   `NetEvent::Disconnected`; interpolation resets its `RenderClock`.
8. With `script-replication`, every session start passes
   `enter_managed_play_service_start`; the C exports refuse a start while
   managed play administration blocks service starts.
9. The verifier that accepts any certificate exists only with
   `insecure-skip-verify` or in tests; the `smoke` example requires it.

## Dependencies

- `acacia-app`, `acacia-ecs`, `acacia-core`, `acacia-events`,
  `acacia-binary`, `acacia-inspection`, `acacia-net-derive`. With
  `script-replication`: `acacia-node`, `acacia-loader`,
  `acacia-scripting-core`, `acacia-script-fields`, `acacia-script-time`;
  `acacia-script-host` with `native-script-replication`; `acacia-ffi-abi`
  with `script-bridge`.
- `postcard`, `serde`, `flume`, `xxhash-rust`, `hmac`, `sha2`; `quinn`,
  `rustls`, `rcgen`, `webpki-roots`, `tokio` with `quic`;
  `tokio-tungstenite`, `tokio-rustls` with `websocket`; `lz4_flex` with
  `compress`.
- Dependents: `acacia-runtime` (feature `acacia-networking`), which adds
  `NetPlugin`, `InterestPlugin` and `EcsIrReplicationPlugin` in
  `crates/acacia-runtime/src/plugins/base/domain.rs` and registers `ffi` in
  `package_ffi.rs`; `acacia` (`networking`); `acacia-net-cdylib`.

## Features

- `default`: every game-layer module plus `quic` and `websocket`.
- `replication`, `prediction`, `authority`, `rpc`: one module each;
  `interpolation` implies `replication`, `interest` implies
  `script-replication`.
- `script-replication`: the ECS-IR path; `native-script-replication`
  adds `acacia-script-host` and `network_methods` (whose expansions name
  `acacia-script-rs`, a dev-dependency).
- `quic`, `websocket`: the transports; without both only loopback is left.
- `script-bridge`: the `ffi` module; `ffi-quic` adds the authenticated
  QUIC exports.
- `insecure-skip-verify`; `tap` (`RawTap`); `compress` (LZ4 payloads);
  `dimension-2d`, `dimension-3d` (transform validators); `server` (empty).

## Testing

- `src/tests/` per module; `tests/integration/main.rs` holds a module per
  area. `cross_module`, `schedule_ordering` and `w45_review` check the shared
  layers over `script_support`, a replicated script and a loopback session;
  `native_replication` uses the same script.
- `tests/native_script_rpc.rs`, `tests/managed_play_admission.rs`,
  `tests/clr_replication/` (CoreCLR).
- Benches `replication_sparse`, `replication_delta_dense`,
  `authority_validation`; the `smoke` example.
- Steps: `breadth.acacia-net`, `breadth.acacia-net.dimensions`,
  `breadth.acacia-net.ffi-quic`; `.config/just/verify/net.just`
  (`net.protocol-unit`, `net.core`, `net.replication`, `net.ffi`, ...);
  the `formal.reachability.net-smoke-example` and bench reachability steps.

## Entry points

- `NetPlugin`, `AllPlugins`, module plugins, `NetSession`; `acacia_net_*` exports in `api/net.toml`.
- `script`: opt-in script surface re-exporting the session (`NetSession`, `ConnectionId`, `SessionRole`), messages (`NetInbox`, `Sender`), transports and server listeners, net errors, auth/QUIC, interest, replication, RPC and the derive macros with `network_methods`.
