# acacia-editor-client

The async client for a running editor's control socket: one NDJSON
request line out, one response line back, over a persistent
`tokio::net::UnixStream`.

Package: none. Zone: tooling.

## Responsibilities

- Sends `EditorHostRequest`s and decodes `EditorHostResponse`s in the
  wire shape of `acacia-editor-protocol` (`encode_request`,
  `decode_response`).
- Finds the editor to talk to: on an explicit socket, or by the project
  it has open.
- Refuses an endpoint another user serves before sending it anything.
- Holds no route logic: it knows only which socket verbs are queries
  (`agentic_route_spec` and `RouteKind::Query`), the `list`, `run` and
  `observe` verbs it sends, and that a `run` of
  `Acacia.Editor.Session.Status` says which session answers.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `EditorClient`: connect, `identify`, `request`, `invoke`, `wait_for_job`, `fork`, the peer check, `EditorClientError` |
| `target` | `resolve_target`, and the project check of a targeted client |

## Key types

- `EditorClient`: one connection to one socket. `fork` opens a second
  connection for concurrent observation that shares the pinned session
  identity, so in-flight replies are never shared.
  A targeted client stays with one session, and checks the project it was
  given against what `identify` answers (`SessionRegistration`)
  before each `invoke`.

## Flow

`resolve_target` uses the given socket, or asks `find_editor`
(`acacia-editor-protocol`) for the editor that holds the project's lock,
windowed or headless, and uses the endpoint its record names. A free lock
is `NoOpenEditor`, whatever the record says, and a record without an
endpoint is `EditorNotAnswering`. It sends nothing. A targeted `invoke`
first runs `identify`, pins the first session identity it sees and
fails if a later answer names a different one. `observe` with a
`waitMs` becomes a loop of short observations until the job page is
terminal, events or a gap arrive, or the deadline passes;
`MAX_OBSERVE_WAIT_MS` bounds the wait.

## Invariants and decisions

1. A request is retried on a fresh connection at most once, and only if
   it is a query, as `identify` is, or failed before any bytes were
   written. A lost mutation reply leaves execution uncertain, so the edit
   is never sent twice.
2. `wait_for_job` never resubmits the invocation after a dropped
   connection; it keeps observing the session-qualified job id.
3. A socket at the expected path is no proof of ownership: the peer
   credentials must name the current user (`verify_peer`).
4. The socket is async so an MCP service loop keeps answering pings while
   the editor works on a long request.
5. `EditorClient::request` accepts only `AgenticRoute` socket verbs and
   rejects plain routes with `UnsupportedSocketVerb` before connecting.

## Dependencies

- `acacia-editor-protocol` for the wire and agentic types,
  `acacia-paths` for the current user; `tokio`, `serde_json`.
- Dependents: `acacia-editor-mcp` and `acacia-editor-cli`.

## Testing

- `src/tests/proxy/mod.rs` runs the client against stub Unix sockets:
  reconnect-once, no replay of unacknowledged or malformed mutation
  replies, waits by job id, the other-user refusal and session pinning
  across forks.
- `src/tests/target.rs` finds editors by the locks the test holds, and
  checks the project they report.
- Step: `breadth.acacia-editor-client`.

## Entry points

- `EditorClient::new`, `EditorClient::targeted` and `resolve_target`.
