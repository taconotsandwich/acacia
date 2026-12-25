# acacia-inspection

The runtime inspection protocol: each domain answers capture and command
requests about a running world through a provider, a registry routes
requests to providers, and a transport port carries them from an editor
or tool to wherever the session runs, a remote socket included.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the wire-safe protocol types: `PlaySessionId`, `InspectionRequest`,
  `InspectionSnapshot`, `InspectionRecord`, `InspectionIdentity`,
  `GraphRevision`, `InspectionUnavailable` and the `InspectionReply` result.
- Owns the `InspectionProvider` contract and the record helpers
  `identity`, `summary_record` and `history_record`.
- Owns `InspectionRegistry` and the per-world `InspectionProviders` resource
  that `register_provider` fills; every target registers the same way.
- Owns the `InspectionTransport` port and `capture_scoped` and
  `command_scoped`.
- With `wire` and `remote`: the authenticated TCP and WebSocket protocol,
  `RemoteInspectionServer` and `RemoteInspectionClient`.
- With `profiler`: `ProfilerInspectionProvider` for the `acacia.profiler`
  domain, and `ProfilerInspectionPlugin`, which installs the profiler and
  registers that provider.
- Owns no domain state and decodes no domain payload: queries, commands
  and record payloads are bytes in each domain's own format.

## Layout

| Module | Responsibility |
|---|---|
| `protocol` | Session ids, requests, records, snapshots, refusals |
| `provider` | `InspectionProvider` and the record helpers |
| `registry` | `InspectionProviderFactory`, `InspectionProviders`, `register_provider`, `InspectionRegistry` |
| `transport` | `InspectionTransport` and the scoped forwarders |
| `remote` (`wire`) | `src/remote/wire.rs`: `WireMessage`, framing, `InspectToken`, `RemoteEndpoint`; with `remote`, `src/remote/server.rs`, `src/remote/client.rs` and the socket layer `src/remote/socket_io.rs` |
| `profiler_provider` (`profiler`) | `ProfilerInspectionProvider`, `ProfilerInspectionPlugin` and the query, command and reply types |

## Key types

- `PlaySessionId`: a random UUID that the session owner mints for each
  session start; requests name the session they mean and snapshots the
  session they came from.
- `InspectionProvider`: `domain`, `prepare` (installs what capture needs
  before the session starts), `capture` against a shared `World`, and
  `command` against a mutable one, which refuses by default.
- `InspectionRegistry`: one provider per domain; `answer_capture` and
  `answer_command` check the session, find the provider and wrap its
  records in an `InspectionSnapshot` with the frame number.
- `InspectionTransport`: `session`, `set_waker` (woken after locks release
  when `session` opens, changes or ends, and on `set_waker` if open),
  `capture` and `command`. `RemoteInspectionClient` implements it here;
  `acacia-editor-runtime` and `acacia-editor-play` do for local sessions.
- `RemoteInspectionServer`: a listener thread, which tries a failed
  accept again, queues requests for the world thread; `drain_captures`
  answers captures on a paused frame, `drain` answers everything, and
  `attach_frame_demand` wakes the runtime when a request arrives.

## Flow

Each package's plugin calls `register_provider` on the app's world in its
`build`. The session owner builds a registry with
`InspectionRegistry::from_world` once the plugins are built, or extends one
with `extend_from_world`, and calls `prepare` on the `App` before the first
tick. A caller sends an
`InspectionRequest` through an `InspectionTransport`; the session owner
answers it on the world thread through the registry, and
`capture_scoped` rejects a snapshot from another session. Over the
network, `acacia-runtime` binds a `RemoteInspectionServer` behind its
`remote-inspection` feature, and editor tools connect a
`RemoteInspectionClient`, which is itself a transport.

## Invariants and decisions

1. Capturing never writes to the world; only `command` mutates, and a
   domain that takes no commands says so in its error.
2. A request for another session is answered with `StaleSession`, so an
   answer from before a restart never passes for one from the running
   session. Every failure to answer is an `InspectionUnavailable`.
3. Registering a domain again replaces its provider; providers read from
   a world register sorted by domain, a stable sort, so the last
   registration of a domain wins on every run.
4. The remote server accepts raw TCP and WebSocket on one port, telling
   them apart by the first bytes. A client must send `ClientHello` with
   `PROTOCOL_VERSION` and the 256-bit token within the handshake timeout;
   anything else gets `AuthRejected`. The client requires
   `PROTOCOL_VERSION` in every `ServerHello`, through one check, and a
   hello without it refuses the client for good. Tokens compare in
   constant time, zero on drop and print redacted.
5. The client's session follows the peer. A `ServerHello` after the
   handshake, as a relay sends when the player behind it is replaced,
   that names another session becomes the client's `session` before the
   requests in flight to the old one end with `SessionEnded`; one that
   names the same session changes nothing.
6. Frames are postcard payloads behind a four-byte big-endian length,
   capped at `MAX_HANDSHAKE_FRAME_BYTES` before authentication and
   `MAX_FRAME_BYTES` after. A full request queue answers
   `ProviderFailed` instead of growing.
7. `RemoteInspectConfig::from_env` returns `None` without a listen
   address, so remote inspection is inert unless configured.
8. The crate forbids `unsafe` code. Providers live in the world they
   inspect, so two apps in one process never see each other's domains.
9. The client pings a quiet connection, one ping at a time, also while a
   request waits: a dead link fails only once something is written. A
   request stays `Stalled` until it is answered or the connection ends.
10. One answer to `GetFrames` holds at most `MAX_FRAME_RECORDS` records, or a single frame, so a
    caller asks again from the frame after the last one it got.

## Dependencies

- Workspace: `acacia-app`, `acacia-binary`, `acacia-core`, `acacia-ecs`;
  `acacia-profiler` with `profiler`. External: `serde`, `thiserror`, `uuid`;
  `postcard`, `sha2` and `zeroize` with `wire`; `tungstenite` with `remote`
  off `wasm32`; `serde_json` with `profiler`.
- Dependents: domain crates that link providers (animation, behavior,
  physics, audio event, UI, `acacia-loader`, `acacia-net`), the play
  and run crates (`acacia-runtime`, `acacia-run`, `acacia-play-child`,
  `acacia-editor-play`, `acacia-editor-runtime`), `acacia-script-cs`
  and the editor crates.

## Features

- `wire`: the protocol types and framing in `src/remote/wire.rs`.
- `remote`: `wire` plus the server and client. `net-transport` is an alias for it.
- `profiler`: the profiler provider, turning on the `profiler` feature of
  `acacia-app`. `profiler-gpu` adds GPU pass timings.

## Testing

- `src/tests/mod.rs`: protocol round trips and session scoping, registry
  building from a world, domain order and replacement, `prepare`, capture
  and command through a transport, and the default transport.
- `src/tests/remote.rs` (with `remote`): tokens, frame limits, TCP and
  WebSocket round trips, rejected tokens, stale sessions, a stalled peer, a
  failed accept, pings while a request waits, a later `ServerHello` that
  changes, repeats or is refused, and session wakes on open, change and drop.
- `src/tests/profiler_provider.rs` (with `profiler`): the profiler plugin and
  provider end to end, and the frames one answer holds.
- `breadth.acacia-inspection` runs the default features, so the remote
  and profiler tests do not run in that step.

## Entry points

- `InspectionProvider` implementations, registered with `register_provider`
  or added with `InspectionRegistry::register`.
- `InspectionRegistry::from_world`, `extend_from_world`, `answer_capture`,
  `answer_command`.
- `RemoteInspectionServer::bind_from_world` and `RemoteInspectionClient`.
