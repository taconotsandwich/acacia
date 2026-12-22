# acacia-editor-client

The async client for a running editor's control socket: one NDJSON
request line out, one response line back, over a persistent
`tokio::net::UnixStream`.

Package: none. Zone: tooling.

## Responsibilities

- Sends `EditorHostRequest`s and decodes `EditorHostResponse`s in the
  wire shape of `acacia-editor-protocol` (`encode_request`,
  `decode_response`).
- Finds the session to talk to: from an explicit socket, or from the
  registrations a project keeps under `sessions_dir`.
- Refuses an endpoint another user serves before sending it anything.
- Holds no route logic: it knows only which socket verbs are queries
  (`agentic_route_spec` and `RouteKind::Query`) and the `list`, `run`,
  `observe` and `agentic.session` / `agentic.stop` verbs it sends.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `EditorClient`: connect, `request`, `invoke`, `wait_for_job`, `fork`, the peer check, `EditorClientError` |
| `target` | `Target`, `HostMode` (`live` or `headless`), `resolve_target`, `registered_sessions` |

## Key types

- `EditorClient`: one connection to one socket. `fork` opens a second
  connection for concurrent observation that shares the pinned session
  identity, so in-flight replies are never shared.
- `Target`: the mode, project and session a caller expects. It is
  checked against the host's `agentic.session` answer
  (`SessionRegistration`) before each targeted `invoke`.

## Flow

`resolve_target` uses the given socket, or reads every registration under
the project's sessions directory, keeps those whose mode, session and
canonical project match, and probes each with `agentic.session` under a
two-second timeout; exactly one match is required. A targeted `invoke`
first asks `agentic.session`, pins the first session identity it sees and
fails if a later answer names a different one. `observe` with a
`waitMs` becomes a loop of short observations until the job page is
terminal, events or a gap arrive, or the deadline passes;
`MAX_OBSERVE_WAIT_MS` bounds the wait.

## Invariants and decisions

1. A request is retried on a fresh connection at most once, and only if
   it is a query or failed before any bytes were written. A lost mutation
   reply leaves execution uncertain, so the edit is never sent twice.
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
  `acacia-paths` for the current user; `tokio`, `serde`, `serde_json`.
- Dependents: `acacia-editor-mcp` and `acacia-editor-cli`.

## Testing

- `src/tests/proxy/mod.rs` runs the client against stub Unix sockets:
  reconnect-once, no replay of unacknowledged or malformed mutation
  replies, waits by job id, the other-user refusal and session pinning
  across forks.
- Step: `breadth.acacia-editor-client`.

## Entry points

- `EditorClient::new`, `EditorClient::targeted` and `resolve_target`.
