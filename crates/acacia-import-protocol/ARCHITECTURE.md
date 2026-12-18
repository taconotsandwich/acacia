# acacia-import-protocol

The wire contract between the import coordinator and an import worker
process: framing, the session handshake, the frames each side sends,
and the structured import failure, all validated on decode.

Package: none. Zone: runtime.

## Responsibilities

- Defines every value that crosses the coordinator and worker boundary
  and the strict JSON codecs for them, including the unframed importer
  request and response payloads that native importers exchange.
- Validates each value on construction and on decode, so a malformed
  or mismatched frame is rejected at the boundary instead of inside the
  pipeline.
- Holds no transport, process or importer logic; `acacia-import` runs
  both sides. The crate forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `lib.rs` | `WorkerInitialization`, `ImporterInvocation`, `CoordinatorFrame`, `WorkerReady`, `WorkerFrame`, `ImporterCompletion`, `ImporterInvocationOutcome`, `WorkerFatal`, `validate_operation_match`, `IMPORT_PROTOCOL_IDENTITY` |
| `framing` | Length-prefixed frame readers and writers for each message, `MAX_FRAME_BYTES`, `FrameError`, and the unframed `encode_importer_request` family |
| `session` | `SessionToken`, `WorkerHello` and `HelloError` |
| `native` | `NativeImporterArtifact`: a native importer library, its package, host role (a `RuntimeRole`, `client` or `server` on the wire), absolute path and digest |
| `managed` | `ManagedImporterRuntime` and `ManagedImporterAssembly`: the .NET host and the digest-pinned assemblies a worker loads managed importers from |
| `provenance` | `WorkerReady::validate_catalog_provenance` and `WorkerCatalogProvenanceError` |
| `failure` | `ImportFailure` with its phase, kind, context, optional `ProcessRunError` and optional first attempt; `validate_failure_match` |

## Key types

- `WorkerInitialization`: engine identity, import target, sorted engine
  packages, native artifacts, optional managed runtime and script crate
  keys; everything a worker needs to build its importer catalog.
- `CoordinatorFrame` (`Initialize`, `Invoke`, `Cancel`, `Shutdown`) and
  `WorkerFrame` (`Ready`, `Progress`, `Completed`, `Fatal`): the two
  directions of a session.
- `ImportFailure`: a failure with an `ImportFailurePhase`, an
  `ImportFailureKind`, an `ImportFailureContext` scoped to a project,
  importer, source or action, and the process error when a subprocess
  failed. When the coordinator cleared a stale import cache entry and
  imported its source again, the second import's failure carries the
  first one (`first_attempt`), and its message ends with a note saying
  so.

## Flow

The coordinator writes the session token as the first frame on the
worker's standard input; the worker answers with a `WorkerHello`
carrying the token, its process id and `IMPORT_PROTOCOL_IDENTITY`. The
coordinator then sends `Initialize`, the worker answers `Ready` with
its catalog, and each `Invoke` gets any number of `Progress` frames
and one `Completed` frame with the same request id. `Cancel` stops the
active invocation and `Shutdown` ends the session; `Fatal` reports a
worker that cannot go on.

## Invariants and decisions

1. Every frame is a 4-byte big-endian length and a JSON payload of at
   most `MAX_FRAME_BYTES`; empty, oversized, truncated payloads,
   unknown fields and trailing values are rejected.
2. The session token travels only on the pipe the coordinator holds,
   never in the worker's environment or command line; it compares in
   constant time and its debug output is redacted.
3. The hello must match protocol identity, process id and token
   exactly; there is no version negotiation after it.
4. Values with invariants deserialize through their validating
   constructors: engine identity is canonical, engine packages and
   artifacts are sorted and unique, artifact paths are absolute, and a
   native artifact's host role must be the runtime role of the target's
   import role (`ImportRole::runtime_role`).
5. `validate_catalog_provenance` ties a worker's catalog to its
   initialization: same engine identity and script crates, built-in
   importers from declared packages (the editor-only `acacia-ui`
   importers on editor targets excepted), and native and managed
   importers from declared artifacts with matching digests.
6. A response must answer the invoked operation, and a failure must
   carry the request's target, phase and context. A `Cancel` that names
   the request that just completed is ignored, because completion and
   cancellation can cross on the two pipes.
7. A failure carries at most one first attempt, which carries none of
   its own; a worker failure carries none, because only the coordinator
   imports again.

## Dependencies

- `acacia-asset` (`std`, `authoring`) for importer requests, responses,
  catalogs, identities and roles; `acacia-core`; `acacia-process-supervisor`
  for `ProcessRunError` inside failures.
- Dependents: `acacia-import` (coordinator and worker),
  `acacia-dylib` (the importer payload codecs for native importers);
  `acacia-editor` in tests.

## Testing

- `src/tests/` covers framing limits and strictness, the hello, frame
  round trips, initialization and artifact validation, catalog
  provenance including managed assemblies and the editor folder rule,
  operation and failure matching, and failure wire values.
- Steps: `breadth.acacia-import-protocol`.

## Entry points

None.
