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
- Owns the `InspectionTransport` port, `capture_scoped` and `command_scoped`.
- With `wire` and `remote`: the authenticated TCP and WebSocket protocol,
  `RemoteInspectionServer` and `RemoteInspectionClient`.
- With `profiler`: `ProfilerInspectionProvider` for `acacia.profiler` and
  `ProfilerInspectionPlugin`, installing the profiler and registering it.
- Owns no domain state and decodes no domain payload: queries, commands
  and record payloads are bytes in each domain's own format.

## Layout

| Module | Responsibility |
|---|---|
| `protocol` | Session ids, requests, records, snapshots, refusals |
| `provider` | `InspectionProvider` and the record helpers |
| `registry` | `InspectionProviderFactory`, `InspectionProviders`, `register_provider`, `InspectionRegistry` |
| `transport` | `InspectionTransport` and the scoped forwarders |
| `remote` (`wire`) | `src/remote/wire.rs`: `WireMessage`, framing, `InspectToken`, `RemoteEndpoint`; with `remote`, `src/remote/server.rs`, `src/remote/client.rs` and `src/remote/socket_io.rs` (`SingleReadStream`, `poll_websocket_message`) |
| `profiler_provider` (`profiler`) | `ProfilerInspectionProvider`, `ProfilerInspectionPlugin` and the query, command and reply types |

## Key types

- `PlaySessionId`: a random UUID the session owner mints per session start;
  requests name the target session and snapshots the answering session.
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
- `RemoteInspectionServer`: a listener thread (retrying failed accepts)
  that caps concurrent handshakes and authenticated sessions and queues
  requests for the world thread; `drain_captures` answers captures on a
  paused frame, `drain` answers everything, and `attach_frame_demand`
  wakes the runtime when a request arrives.

## Flow

Each package's plugin calls `register_provider` on the app's world in
`build`. Once plugins are built, the session owner builds a registry via
`InspectionRegistry::from_world` (or extends one with `extend_from_world`)
and calls `prepare` on the `App` before the first tick. Callers send
`InspectionRequest` through `InspectionTransport`; the session owner answers
on the world thread via the registry, and `capture_scoped` rejects snapshots
from other sessions. Over the network, `acacia-runtime` binds
`RemoteInspectionServer` behind `remote-inspection`, and editor tools
connect `RemoteInspectionClient`, which implements `InspectionTransport`.

## Invariants and decisions

1. Capturing never writes to the world; only `command` mutates, and a
   domain that takes no commands says so in its error.
2. A request for another session is answered with `StaleSession`, so an
   answer from before a restart never passes for one from the running
   session. Every failure to answer is an `InspectionUnavailable`.
3. Registering a domain again replaces its provider; providers read from
   a world register sorted by domain, a stable sort, so the last
   registration of a domain wins on every run.
4. The remote server accepts raw TCP and WebSocket on one port by peeking
   the first bytes, caps concurrent handshakes at `MAX_HANDSHAKES` and
   authenticated sessions at `MAX_CONNECTIONS` (closing excess sockets),
   and requires `ClientHello` with `PROTOCOL_VERSION` and the 256-bit token
   within `HANDSHAKE_TIMEOUT`; anything else gets `AuthRejected`. The
   client requires `PROTOCOL_VERSION` in every `ServerHello`, through one
   check, and a hello without it refuses the client for good. Tokens
   compare in constant time, zero on drop and print redacted.
5. The client's session follows the peer. A later `ServerHello` (as a relay
   sends when its player is replaced) naming another session updates
   `session` before in-flight requests to the old one fail with
   `SessionEnded`; one naming the same session changes nothing.
6. Frames are postcard payloads behind a four-byte big-endian length,
   capped at `MAX_HANDSHAKE_FRAME_BYTES` before authentication and
   `MAX_FRAME_BYTES` after. A full request queue answers `ProviderFailed`
   instead of growing.
7. `RemoteInspectConfig::from_env` returns `None` without a listen
   address, so remote inspection is inert unless configured.
8. The crate forbids `unsafe` code; world-local providers isolate multiple
   apps in one process.
9. The server drops an authenticated connection silent past `IDLE_TIMEOUT`,
   answering `Ping` on the connection thread even when paused. WebSocket
   polls cap reads to one per poll via `SingleReadStream` and
   `poll_websocket_message` so dripping peers still hit timeouts and
   shutdown. The client pings a quiet link, one ping at a time, also while
   a request waits so dead links fail on write; waiting requests stay
   `Stalled`.
10. One `GetFrames` answer holds at most `MAX_FRAME_RECORDS` records (or a
    single frame), so callers ask again from the next frame.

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
- `src/tests/remote.rs` and `src/tests/remote_websocket.rs` (`remote`):
  tokens, frame limits, TCP/WebSocket round trips, rejected tokens, stale
  sessions, stalled, dripping or idle peers, chunked/fragmented WebSocket
  frames, handshake and session caps, pings across a pause or waiting
  request, failed accepts, later `ServerHello` handling, and session wakes.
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
