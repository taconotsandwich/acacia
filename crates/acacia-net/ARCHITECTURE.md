# acacia-net

The engine's networking: a world-owned `NetSession` over QUIC, WebSocket or
in-memory transports, typed messages, and the game layer above them:
replication, prediction, interpolation, interest, authority and RPCs.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Owns the network driver, the connection lifecycle, channels, the frame
  codec, connection authentication and ACJT join tickets.
- `ReplicationPlugin` mirrors the replicated fields of Rust and C# scripts from server to clients.
- Holds no C exports: `acacia-net-ffi` owns the `acacia_net_*` ABI that
  managed C# code uses and reaches this crate through its public items.
- Leaves anti-cheat to games. Default validators catch obvious violations.

## Layout

| Module | Responsibility |
|---|---|
| `src/core/net.rs`, `src/core/net/` | `NetSession`, `ConnectionId`, `NetEvent`, `SessionRole`, `SessionState`, `SessionGeneration` |
| `src/core/plugin.rs` | `NetPlugin`: per-type senders and inboxes; installs `net_drain`, `net_publish_bound` and `net_flush` |
| `src/core/runtime.rs`, `src/core/runtime/` | The network driver, its bounded command, inbox and event queues, and a record of each open connection |
| `src/core/transport/` | `TransportConfig`, `NetworkEndpoint`, `NetworkListener`, `NetworkServerOptions`, `NetworkClientOptions`, `WebSocketServerSecurity`, QUIC (`InboundBudget`: a connection has `INBOUND_GUARANTEED_BYTES_PER_CONNECTION` of the inbound bytes to itself, and its stream frames hold at most `INBOUND_BYTE_BUDGET_PER_CONNECTION` of those all share; `read_frame_body` holds a connection's active stream bodies to the slowest link waited for, crediting up to one connection stream budget of sibling progress, and closes the connection when a body falls behind), WebSocket, loopback. In a full inbound queue a reliable frame waits, which holds its own peer back; only a datagram is dropped |
| `src/core/launch.rs` | The launch keys that configure a start: `from_launch` of `NetworkServerOptions` and `NetworkClientOptions`, and the bound endpoints `net_publish_bound` publishes |
| `src/core/link.rs`, `src/core/runtime/driver/link.rs` | The `net.sim.*` launch keys, and the latency, jitter and loss the driver simulates for every transport and role; C# WebSocket clients have no driver |
| `codec`, `message`, `channel`, `sender` | `FrameHeader`, `ReplicationCodecError` and bounded postcard values; `MessageTypeId`, `NetMessage`, `NetInbox`; `ChannelKind`; `Sender` |
| `src/core/auth.rs`, `join_ticket` | `AuthHandler`, `NetworkCredentials`; ACJT tickets (HMAC-SHA256, replay cache) |
| `authority` | `NetworkOwner`, `NetworkAuthorityScope`, `NetworkValidator` (covers components and Rust scripts, not C# script state), `AuthorityPlugin` (`net_validate`) |
| `interest` | `InterestPlugin`, `InterestTracker`: the entities relevant to each client, from a spatial grid and visibility rules (`net_interest`) |
| `replication::server`, `replication::client`, `replication::wire`, `replication::runtime` | Script replication: server emission from the scripts it keeps between ticks (`kept.rs`), client apply, wire types, the plugin; `src/replication/script/` holds the schema catalog and the snapshot codec |
| `src/replication/entity.rs`, `src/replication/entity/` | `NetworkEntityId`, `NetworkEntityRegistry` (ids of the server's entities), `NetworkEntityMappings` (the local entity behind each peer's ids, reserved ahead of its snapshot or active) |
| `src/replication/bridge.rs`, `native_transport` | `ReplicationBridgeSession` (bounded batch leases) and the native carrier of its batches |
| `interpolation`, `src/replication/script_interpolation.rs` | `InterpolationConfig` and the blend of one value (`Interpolate`); the samples and the pass that writes blended script fields |
| `prediction`, `src/rpc/prediction.rs` | `InputSeq` and `InputBuffer`; predicted RPCs, which run at once and replay on top of a confirmed snapshot |
| `core::wire`, `core::net_serializable` | NetWire payloads, RPC shapes, per-payload entity mappings and recursion depth |
| `rpc` | Script RPCs: `RpcTarget`, `queue_script_rpc`, `take_script_rpc`, `ScriptRpcInbox`, `RpcContext` |
| `inspection` | The `acacia.net` inspection provider, which `NetPlugin` registers: `NetInspection`, and `NetInspectionCommand` to change the simulated link |
| `src/engine.rs`, `src/__private.rs`, `src/script.rs` | Cross-crate engine plumbing (`NetMessageEngine`, raw/status helpers, `NetSessionEngine` for starts on an address and a transport, the `script-bridge` operations), derive expansion targets, and closed script API |

## Key types

- `NetSession`: the World's session resource. `start_client(NetworkClientOptions)`,
  `start_server` and `start_host` (`NetworkServerOptions`) and `stop` drive it, each start advancing
  `SessionGeneration`. `ConnectionId` has no public constructor or number: `engine::connection_id` makes one. `bound_endpoints` is what a server or host listens on, real ports included.
- `NetworkServerOptions`, `NetworkClientOptions`: what a start takes, built in
  code or from `LaunchValues`. Every listener names its IP `host`. `NetworkEndpoint`: one address and its text.
- `NetPlugin`: the builder. `transport`, `auth`, `same_thread`, and
  `send`, `recv` or `bidir` per message type.
- `NetMessage`, `MessageTypeId`: a NetWire payload sealed by `engine::NetMessageEngine` (`NetWire` itself by
  `__private::SealedNetWire`, which the derives implement) and its id, xxh64 of module path and name
  (`from_path`) or C# type name (`from_type_name`), with `from_raw_unchecked` and `value`.
- `NetInbox<T>` and `Sender<T>`: the per-type receive resource and the
  cloneable send handle, which encodes on the engine thread.
- `ChannelKind`: `ReliableOrdered`, `ReliableUnordered`, `Unreliable`.
  Ordering holds per message type only; RPCs ride `ReliableOrdered`.
- `QuicClientTrust`: WebPKI roots, custom roots or a pinned certificate.
  `JoinTicketIssuer` and `JoinTicketAuthenticator` handle ACJT tickets, whose bytes leave only as credentials or base64url.

## Flow

1. `EarlyUpdate`: `net_drain` pumps the driver, fills the inboxes and sends
   `NetEvent`s. `net_interest` and `net_validate` follow it to take disconnects,
   and `net_publish_bound` to publish a server's bound endpoints as launch values.
2. `EarlyUpdate`: `net_replication_transport_receive` feeds the bridge, then `net_replication_apply`
   applies the batches, dispatches script RPCs, replays predicted ones and interpolates fields.
3. `LateUpdate`: `net_validate` (after the late updates of scripts) and `net_interest` run
   before `net_replication_emit`, which `net_replication_transport_send` follows.
4. `net_flush` ends `LateUpdate` and pumps the driver: this frame's sends go out.

## Invariants and decisions

1. Order comes from named sets and `configure_set_order` edges, not from
   plugin add order. An edge to a set that nothing installed is dropped.
2. One `NetSession` per World: a second `NetPlugin` panics. Its status and bound endpoints
   share one lock, so a reader never mixes two generations. A start gives the replication
   bridge its role at once: a script has the session's authority in that same frame.
3. The driver is inert until a start builds an endpoint; `NetPlugin` opens
   no socket, no launch key starts a session, and an unconfigured transport
   fails closed. `same_thread` pumps the driver inside `net_drain`.
4. Every queue is bounded: 4096 commands within 64 MiB, 1024 records per typed inbox, `ENGINE_EVENT_QUEUE_CAPACITY`
   events, 64 MiB of simulated-link messages per direction, the `MAX_REPLICATION_BRIDGE_BATCHES` family; a payload by
   `MAX_APPLICATION_PAYLOAD_BYTES`. When a raw inbox is full, the peer that holds most loses its oldest record or, if
   lossless, its link. Of the raw inboxes' 64 MiB, 24 KiB are a peer's own; past them it takes no more than it leaves.
5. Message type ids hash names (xxh64), never `TypeId`: C# and peers built apart agree.
6. Each `NetInbox<T>` has one consumer.
7. Interest and authority drop per-connection state on `NetEvent::Disconnected`;
   script replication drops that of a departed peer when it next receives.
8. With `replication`, `enter_managed_play_service_start` refuses a session
   start while managed play administration blocks service starts.
9. The verifier that accepts any certificate exists only with
   `insecure-skip-verify` or in tests; the `smoke` example requires it.
10. A launch value can be a secret: its error names the key, never the value.
11. The `net.sim.*` launch keys are read once per session start. What an
    inspection command sets in their place ends with that session's generation.
12. A script snapshot names its type and fields by position in the agreed schema: only a catalog of
    that schema can read it. It holds the fields changed since the client's last one, or all of them
    after a full resync. The client refuses fewer for a script it lacks or beside an input
    acknowledgement, and writes them into one it has: a script attached again is removed a batch before.
    A C# script the server ends, alone or with its entity, runs its callbacks, then the detach hooks.
13. An emit does not walk the scripts when none was attached or removed: `KeptScripts` has
    the replicated entities, scripts, owners and node instances, updated from the change
    stamps of the ECS and the revisions of `ManagedScriptStore`. It reads the world anew
    after an error, a full resync, a new catalog, or another writer of `NetworkEntityRegistry`.
14. A client makes a node instance whole, from its asset. A node is sent on its own if it
    joins one the client has, copies a node of it, is below another one or lost its root.
15. A node that only one role has now gets no network id (`server/roles.rs`). A client makes
    the client-only ones of an asset as local nodes, which go with the replica above them.
16. A QUIC server lets a peer park `STREAM_RECEIVE_WINDOW` (256 KiB) unread on each of its streams.

## Dependencies

- `acacia-app`, `acacia-ecs`, `acacia-core`, `acacia-events`, `acacia-binary`,
  `acacia-inspection`, `acacia-net-derive`. With `replication`: `acacia-node`,
  `acacia-loader`, `acacia-scripting-core`, `acacia-script-fields`,
  `acacia-script-time`; `acacia-script-host` with `native-script-replication`.
- `postcard`, `serde`, `flume`, `xxhash-rust`, `hmac`, `sha2`, `base64`; `quinn`, `rustls`,
  `rcgen`, `webpki-roots`, `tokio` with `quic`; `tokio-tungstenite`,
  `tokio-rustls` with `websocket`; `lz4_flex` with `compress`.
- Dependents: `acacia-net-ffi`; `acacia` (`networking`); `acacia-runtime`
  (`acacia-networking`), whose `src/plugins/base/domain.rs` adds the plugins.

## Features

- `default`: `native-script-replication`, `quic` and `websocket`.
- `replication`: the whole game layer, which is the modules `replication`,
  `rpc`, `prediction`, `interpolation`, `interest` and `authority`.
- `native-script-replication`: implies `replication`; adds Rust scripts through
  `acacia-script-host`, and `network_methods`, `server_rpc` and `client_rpc`
  (whose expansions name `acacia-script-rs`, a dev-dependency).
- `script-bridge`: implies `replication`; adds `engine` items for `acacia-net-ffi`.
- `quic`, `websocket`: the transports; without both only loopback is left.
- `insecure-skip-verify`; `tap` (`RawTap`); `compress` (LZ4 payloads);
  `dimension-2d`, `dimension-3d` (transform validators); `server`, which gates
  nothing and takes what the `server` feature of `acacia-runtime` forwards.

## Testing

- `src/tests/` per module; `tests/integration/main.rs` holds a module per area, and
  `script_support` a replicated script; `tests/native_script_rpc.rs` needs its feature.
- Benches `replication_sparse` and `replication_dense`, over the script path of
  `benches/support/`; `authority_validation`; the `smoke` example.
- Steps: `breadth.acacia-net`, `breadth.acacia-net.dimensions`, those of
  `.config/just/verify/net.just`, and the reachability of the example and benches.

## Entry points

- `NetPlugin`, `ReplicationPlugin`, `InterestPlugin`, `AuthorityPlugin`, `NetSession`.
- `script`: opt-in script surface re-exporting the session (`NetSession`, `ConnectionId`, `SessionRole`), messages (`NetInbox`, `Sender`), transports and server listeners, net errors, auth/QUIC, interest, replication, RPC, the derive macros and the RPC attributes.
