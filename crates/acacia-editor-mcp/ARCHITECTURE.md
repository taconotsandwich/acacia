# acacia-editor-mcp

A Model Context Protocol server that lets an agent drive a running editor
or a headless authoring session. It forwards each tool call to the
control socket of the one host it targets.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- `serve` resolves the one target host its `McpOptions` name through
  `resolve_target`, then serves it.
- Serves the tools `editor.list`, `editor.run` and `editor.observe`
  defined by `agentic::editor_tool_definitions`, mapped to the
  `list`, `run` and `observe` host calls.
- Serves MCP over stdio by default, or over streamable HTTP at `/mcp`
  when given `HttpOptions`, optionally behind TLS.
- Guards the HTTP transport with bearer tokens: a full token and an
  optional read-only token.
- The binary fills the options from `--host`, `--project`, `--socket`,
  `--session`, `--http` and the TLS flags, or from the
  `ACACIA_EDITOR_MCP_*` variables.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `McpOptions`, `serve`: the runtime, target resolution, and the stdio transport |
| `error` | `McpServerError` |
| `server` | `EditorMcpServer`, the `rmcp` handler, and `REQUEST_TIMEOUT` |
| `tools` | `tool_list`, `build_request`, `ToolRequestError`, `call_tool` and image extraction |
| `http` | `HttpOptions`, `TlsFiles`, `DEFAULT_HTTP_ADDRESS`, `serve`, `bind`, `serve_on`, `access_for`, `Access`, `HttpToken`, `HttpTransportError`, the token gate and the TLS accept loop |
| `src/main.rs` | The binary: `parse_options`, stderr logging and tracing (`init_process_logging`, default `warn`) |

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
   than the longest `editor.observe` wait) or on cancellation. Both are
   checked before the operation, and an interrupted call is reported as
   uncertain and never replayed.
3. Editor failures and terminal job states other than success come back
   as tool error results, not protocol errors. Each `pngBase64` field
   becomes an image content block.
4. A bare `--http` binds loopback port 8422 (`DEFAULT_HTTP_ADDRESS`).
   Off loopback a token is always required: the supplied one, or a
   random one written to a file only this user can read. `serve` refuses
   plain HTTP off loopback unless `allow_plain` (`--allow-plain-http`)
   is set.
5. Tokens come from the environment only, never the command line. A
   read-only token reaches a server of its own that marks every run
   `readOnly`, and the session decides what counts as reading.
6. The editor registry is initialized empty: this process names no
   routes of its own.

## Dependencies

- `acacia-editor-client`, `acacia-editor-protocol`, `acacia-paths`,
  `acacia-process-supervisor` (tracing), `rmcp`, `axum`, `hyper`,
  `tokio-rustls`, `rustls`, `tokio`.

## Testing

- `src/tests/`: what `serve` refuses, request building, tool results,
  token access and agent task flows against test hosts;
  `src/tests/options.rs` covers the binary's option parsing.
- `tests/integration/`: the binary as a process, including HTTP access,
  token files, TLS, read-only tokens, tracing, and stderr logging under
  `RUST_LOG` without corrupting stdio.
- Step: `fast.editor-mcp-tests`.

## Entry points

- `serve` with an `McpOptions`.
- The `acacia-editor-mcp` binary (`src/main.rs`), which calls it.
