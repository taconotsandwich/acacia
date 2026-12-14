# acacia-graph-import

The import worker's typed-data importer for authored graphs: it compiles a
`type = "Graph"` `.acaciadata` source with the compiler of its domain and
bakes the immutable `GraphView` the editor and games show.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Owns `GraphImporter` and `register`, which installs it with the domain
  compilers whose packages are both compiled in and enabled: shader,
  animation, audio and behavior graphs.
- Analyzes a source (action variant, asset dependencies) and imports it:
  the domain's runtime outputs plus a `view.acaciadata` subasset baked
  with `acacia-graph-view-build`.
- Holds no graph language or domain rules: the document and the compiler
  contract come from `acacia-graph`, each compiler from its domain crate.

## Layout

| Module | Responsibility |
|---|---|
| `acaciadata_graph` | `GraphImporter`: parse, `graph_action_variant`, dependency analysis, compile, output checks, and staged install of the outputs |
| `acaciadata_graph::view` | `append_graph_view_output`: a `GraphViewSnapshot` of the source, encoded as the `view.acaciadata` output |
| `fixture_compilers` (with `import-worker-fixtures`) | Test-only domains for the editor's import worker fixtures |

## Key types

- `GraphImporter`: the `TypedDataImporter` for the `Graph` type, holding
  a `GraphCompilerRegistry`.
- `GraphCompilerPackages`: which compiler domains the project enables.

## Flow

1. `analyze` parses the source once, builds the action variant (handler
   version, domain, compiler version, `GRAPH_VIEW_ENCODER_VERSION`) and
   compiles to collect the asset dependencies the graph resolves.
2. `execute` compiles again against the declared dependencies, appends the
   baked view, checks the outputs and installs them.
3. Outputs are staged beside the cache files, committed together, and
   rolled back on failure.

## Invariants and decisions

1. A `Graph` source is never copied through: the importer registers even
   without compilers, and a domain with no registered compiler fails the
   import.
2. Compile errors and error diagnostics fail the import; a failed
   recompile keeps the last good artifact.
3. No output may keep the authoring-only `Graph` type, and auxiliary
   output names must be unique, safe file names with a loader suffix.
4. The dependencies execution resolves must match the analysis, and every
   dependency must be an asset of the project registry.
5. Every subasset is stored at the standard per-id cache location, like
   any other imported asset.
6. A change to a compiler's version or to the view encoder changes the
   action variant, so the graph reimports.

## Dependencies

- `acacia-graph`, `acacia-graph-view-build`, `acacia-import-core`,
  `acacia-asset` (`authoring`), `acacia-core`.
- Optional compilers, each with its `graph-authoring` feature:
  `acacia-shader` (`rendering`), `acacia-animation3d` (`animation3d`),
  `acacia-audio-source-graph` (`audio`), `acacia-behavior` (`behavior`).
- Dependent: `acacia-import`, which turns on each compiler feature with
  its package.

## Features

- `rendering`, `animation3d`, `audio`, `behavior`: link that domain's
  compiler.
- `import-worker-fixtures`: the fixture domains, turned on by
  `acacia-import`'s `import-worker-fixtures`.
- `test-audio`: integration-test-only feature enabling `audio`,
  `acacia-audio`, and `acacia-audio-device` for runtime loading checks.

## Testing

- `src/tests/acaciadata_graph/mod.rs`: a reserved `Graph` type without a
  compiler, installed runtime outputs, the action variant, last-good
  preservation, the refused `Graph` output type and a wrong schema.
- `src/tests/compiler_registration.rs`: each domain compiler registers
  only when its package is enabled.
- `tests/integration/graph_animation3d_import.rs` (`animation3d` feature)
  and `tests/integration/graph_audio.rs` (`test-audio` feature): end-to-end
  graph compilation, `GraphView` subasset emission, `AnimationGraphLoader`
  and `SourceGraphLoader` runtime round-trips, and invalid graph refusal.
- Steps: `breadth.acacia-graph-import`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`.
