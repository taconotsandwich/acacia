# acacia-editor-mcp

A Model Context Protocol server that lets an agent drive a running editor
or a headless authoring session. It forwards each tool call to the
control socket of the one editor it targets. `acacia mcp` serves it.

Package: `acacia-agent`. Zone: tooling.

## Responsibilities

- `serve` finds the one editor its `McpOptions` name, by its socket or by
  the project it has open, through `resolve_target`, then serves it.
- Serves the tools `list`, `run` and `observe` defined by
  `agentic::editor_tool_definitions`, each mapped to the host call of
  the same name.
- Serves MCP over stdio by default, or over streamable HTTP at `/mcp`
  when given `HttpOptions`, optionally behind TLS.
- Guards the HTTP transport with bearer tokens: a full token and an
  optional read-only token.
- Reads no command line and no environment: `acacia-cli`'s `mcp` module
  fills the options.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `McpOptions`, `serve`: the runtime, target resolution, and the stdio transport |
| `error` | `McpServerError` |
| `server` | `EditorMcpServer`, the `rmcp` handler, and `REQUEST_TIMEOUT` |
| `tools` | `tool_list`, `build_request`, `ToolRequestError`, `call_tool` and image extraction |
| `http` | `HttpOptions`, `TlsFiles`, `DEFAULT_HTTP_ADDRESS`, `serve`, `bind`, `serve_on`, `access_for`, `Access`, `HttpToken`, `HttpTransportError`, the token gate and the TLS accept loop |

## Key types

- `McpOptions`: the target and the transport of one server;
  `HttpOptions` holds the address, TLS files and tokens.
- `EditorMcpServer`: one handler over one targeted `EditorClient`.
  Clones share that client; each call forks a connection of its own, so
  calls in flight run side by side.
- `Access`: the full and read-only tokens a listener requires.

## Invariants and decisions

1. A missing target is an error, never a guess.
2. A tool call is cut off after `REQUEST_TIMEOUT` (35 seconds, longer
   than the longest `observe` wait) or on cancellation. Both are
   checked before the operation, and an interrupted call is reported as
   uncertain and never replayed.
3. Editor failures and terminal job states other than success come back
   as tool error results, not protocol errors. Each `pngBase64` field
   becomes an image content block.
4. `DEFAULT_HTTP_ADDRESS` is loopback, port 8422. Off loopback a token
   is always required: the supplied one, or a random one written to a
   file only this user can read. `serve` refuses plain HTTP off loopback
   unless `allow_plain` is set.
5. A read-only token reaches a server of its own that marks every run
   `readOnly`, and the session decides what counts as reading.
6. Every `list` and `run` the server forwards states `Caller::Agent`, so the
   editor lists and runs only the routes marked for agents; a caller cannot
   state otherwise.
7. The editor registry is initialized empty: this process names no
   routes of its own.

## Dependencies

- `acacia-editor-client`, `acacia-editor-protocol`, `acacia-paths`,
  `rmcp`, `axum`, `hyper`, `tokio-rustls`, `rustls`, `tokio`.
- Dependent: `acacia-cli`, behind its `acacia-agent` feature.

## Testing

- `src/tests/`: what `serve` refuses, request building, tool results and
  token access, against test hosts.
- `acacia-cli`'s `tests/integration/mcp.rs` runs the server as a process,
  over stdio and HTTP; its `editor_sessions/agent_tasks.rs` runs agent
  tasks against a real headless session.
- Step: `fast.editor-mcp-tests`.

## Entry points

- `serve` with an `McpOptions`.
