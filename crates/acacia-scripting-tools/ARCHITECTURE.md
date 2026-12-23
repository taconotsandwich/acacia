# acacia-scripting-tools

The language-neutral contract through which a host lists and runs the
routes a script language serves: serde request, answer and descriptor
shapes, route-name validation and the `AgenticProvider` trait.

Package: none. Zone: runtime.

## Responsibilities

- Owns the messages that cross between a host and a script language for
  routes. Only these serialized values cross: a language keeps its
  own tasks or futures, and nothing specific to one language, Rust
  included, is part of the contract.
- Owns the route-name rules: the characters and length of any name
  (`is_valid_name`, `validate_name`: 1 to 160 ASCII letters, digits, dots,
  underscores or hyphens), and the owner-first name of a route that a script
  or native plugin declares (`validate_script_route_name`).
- Owns `RouteScope`, which the engine's routes and script routes share.
- Holds no transport, no job store and no `unsafe` code
  (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The whole contract: requests, answers, descriptors, errors, name validation, `AgenticProvider` |

## Key types

- `RouteRequest`: what a host asks, tagged by `operation`:
  `routeList`, `routeStart`, `routePoll`, `routeCancel`,
  `routeAbandon`. `from_parts`, `operation` and `arguments` serve a
  transport that carries the operation and its arguments apart.
- `AgenticInvocation`: a language's answer to start, poll or cancel,
  `Pending` or `Complete` with an `AgenticOutcome` (a value or a
  `RouteError` with a code and message).
- `RouteDescriptor`: a route's name, description, `RouteScope`
  (`Launcher`, `Project`, `Session` or `Window`), `RouteKind` (`Query` or
  `Mutation`), the `agent` mark (whether agents may call it) and input and
  output JSON schemas. Scope, kind and agent have no default: a descriptor
  that omits one fails to decode.
- `AgenticProvider`: one language as a host sees it. Implementors write
  `call`; `list` and `invoke` decode its JSON answer.

## Invariants and decisions

1. A started invocation belongs to the language until it answers with a
   terminal `AgenticInvocation`. `Abandon` makes the language forget an
   invocation that ignored `Cancel`; it answers `abandoned` and runs none
   of that invocation's code again.
2. Descriptors, calls and errors reject unknown fields, so a language
   that drifts from the shapes fails to decode instead of losing data.
3. `tests/fixtures/provider_messages.json` is the contract in bytes. The
   C# side reads the same file in `RouteTests`
   (`dotnet/Acacia/Editor/Tests/RouteTests.cs`), which keeps both
   languages reading and writing the same messages.
4. A script's route name is `<Owner>.<scope>.<Service>.<Operation>` or
   `<Owner>.<scope>.<Operation>`, where the scope is `Launcher`, `Project`,
   `Editor.Session` or `Editor.Window`. Every segment is PascalCase, the
   owner is not `Acacia`, and the first segment after the scope does not
   repeat its last word. `tests/fixtures/route_names.json` holds the names
   that each language accepts and refuses. C# reads it in
   `SourceGeneratorTests.Routes.cs` (`dotnet/Acacia/Engine/Tests/`) and in
   `RouteTests`.

## Dependencies

- External only: `serde`, `serde_json`, `thiserror`.
- Dependents: `acacia-editor-host` (`ManagedTools` and `RustTools`
  providers, jobs), `acacia-editor-protocol`, `acacia-editor-rs`,
  `acacia-script-manifest` and `acacia-script-rs-derive` (route-name
  checks).

## Testing

- `tests/integration/main.rs` round-trips every message of
  `tests/fixtures/provider_messages.json`, judges every name of
  `tests/fixtures/route_names.json` and drives a scripted
  `AgenticProvider`.
- Steps: `breadth.acacia-scripting-tools`.

## Entry points

- `AgenticProvider`, implemented per language by `acacia-editor-host`
  (`crates/acacia-editor-host/src/agentic.rs`).
