# acacia-editor-mcp

A Model Context Protocol server that lets an agent work on a project, in
its open editor and without one. It hands each tool call to the host it
was given, which knows where the call's route runs. `acacia mcp` serves
it.

Package: `acacia-agent`. Zone: tooling.

## Responsibilities

- `serve` answers MCP clients with what a `ToolHost` answers, over the
  `Transport` it is given: the pipes of one stdio client, or streamable
  HTTP at `/mcp` with `HttpOptions`, optionally behind TLS.
- Serves the tools `list`, `run` and `observe` defined by
  `agentic::editor_tool_definitions`, each a `ToolCall` with checked
  arguments.
- Guards the HTTP transport with bearer tokens: a full token and an
  optional read-only token.
- Runs no route and looks for no editor, and reads no command line and
  no environment: `acacia-cli`'s `mcp` module holds the host, over the
  router of its command line, and fills the options.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `Transport`, `serve`: the runtime and the stdio transport |
| `host` | `ToolHost`, the trait the server is handed, with `HostError` |
| `error` | `McpServerError` |
| `server` | `EditorMcpServer`, the `rmcp` handler, and `REQUEST_TIMEOUT` |
| `tools` | `tool_list`, `ToolCall`, `ToolRequestError`, `call_tool` and image extraction |
| `http` | `HttpOptions`, `TlsFiles`, `DEFAULT_HTTP_ADDRESS`, `serve`, `bind`, `serve_on`, `access_for`, `Access`, `HttpToken`, `HttpTransportError`, the token gate and the TLS accept loop |

## Key types

- `ToolHost`: answers a `ToolCall` with the `EditorHostResponse` an
  editor would give. A refusal is such an answer; a `HostError` says that
  nobody answered.
- `EditorMcpServer`: one handler over one shared `ToolHost`, whose clones
  answer calls in flight side by side.
- `Access`: the full and read-only tokens a listener requires.

## Invariants and decisions

1. The server blocks its one thread on nothing: a host's answer is a
   future, and work that takes long is a job the host answers at once.
2. A tool call is cut off after `REQUEST_TIMEOUT` (35 seconds, longer
   than the longest `observe` wait) or on cancellation. Both are
   checked before the operation, and an interrupted call is reported as
   uncertain and never replayed.
3. Failures and terminal job states other than success come back as tool
   error results, not protocol errors. Each `pngBase64` field becomes an
   image content block.
4. `DEFAULT_HTTP_ADDRESS` is loopback, port 8422. Off loopback a token
   is always required: the supplied one, or a random one written to a
   file only this user can read. `serve` refuses plain HTTP off loopback
   unless `allow_plain` is set.
5. A read-only token reaches a server of its own that marks every run
   `readOnly`. Whoever runs the route refuses it unless it is a query,
   whatever its scope.
6. Every `list` and `run` states `Caller::Agent`, so only the routes
   marked for agents are listed and run; a client cannot state otherwise.
7. `serve` installs an empty editor registry unless its process has
   installed one: this crate names no routes of its own.

## Dependencies

- `acacia-editor-protocol`, `acacia-paths`, `rmcp`, `axum`, `hyper`,
  `tokio-rustls`, `rustls`, `tokio`, `thiserror`; `acacia-editor-client`
  for tests.
- Dependent: `acacia-cli`, behind its `acacia-agent` feature.

## Testing

- `src/tests/`: what `serve` refuses, the check of a call, tool results
  and token access, against test hosts.
- `acacia-cli`'s `tests/integration/mcp.rs` runs the server as a process,
  over stdio and HTTP; its `editor_sessions/agent_routes.rs` runs routes
  of each scope with each kind of editor open, and
  `editor_sessions/agent_tasks.rs` agent tasks in a real headless session.
- Step: `fast.editor-mcp-tests`.

## Entry points

- `serve` with a `ToolHost` and a `Transport`.
