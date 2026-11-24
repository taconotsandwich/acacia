# acacia-graph-import

The import worker's typed-data importer for authored graphs: it compiles a
`type = "Graph"` `.acaciadata` source with the compiler of its domain.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Owns `GraphImporter` and `register`, which installs it with the domain
  compilers whose packages are both compiled in and enabled: shader
  (`acacia-rendering3d`), animation, audio and behavior graphs.
- Analyzes a source (action variant, asset dependencies) and imports it:
  the domain's runtime outputs.
- Holds no graph language or domain rules: the document and the compiler
  contract come from `acacia-graph`, each compiler from its domain crate.

## Layout

| Module | Responsibility |
|---|---|
| `acaciadata_graph` | `GraphImporter`: parse, `graph_action_variant`, dependency analysis, compile, output checks, and staged install of the outputs |
| `acaciadata_graph::resolver` | The `GraphAssetResolver` a compile reads through: the project's asset ids, and the authored sources of the project Graphs a compiler builds on, each recorded with the key it resolved from |
| `fixture_compilers` (with `import-worker-fixtures`) | Test-only domains for the editor's import worker fixtures |

## Key types

- `GraphImporter`: the `TypedDataImporter` for the `Graph` type, holding
  a `GraphCompilerRegistry`.
- `GraphCompilerPackages`: which compiler domains the project enables.

## Flow

1. `analyze` parses the source once, builds the action variant (handler
   version, domain, compiler version) and compiles to collect the asset
   dependencies the graph resolves. Every Graph source the compiler reads
   becomes a source input under its key, so an edit to it imports the
   reading Graph again.
2. `execute` compiles again against the declared dependencies, reading
   only the sources analysis resolved and refusing a compile that reads
   another set, then checks the outputs and installs them. Both passes name
   the imported asset in the `GraphCompileContext`, so a compiler can address
   the subassets it publishes.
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
6. A change to a compiler's version changes the action variant, so the
   graph reimports.

## Dependencies

- `acacia-graph`, `acacia-import-core`, `acacia-asset` (`authoring`),
  `acacia-core`.
- Optional compilers, each with its `graph-authoring` feature:
  `acacia-material` (`rendering`), `acacia-animation2d` (`animation2d`),
  `acacia-animation3d` (`animation3d`), `acacia-audio-source-graph` (`audio`),
  `acacia-behavior` (`behavior`).
- Dependent: `acacia-import`, which turns on each compiler feature with
  its package.

## Features

- `rendering`, `animation2d`, `animation3d`, `audio`, `behavior`: link that
  domain's compiler. `acacia-import` turns on `rendering` with its
  `acacia-rendering3d` feature.
- `import-worker-fixtures`: the fixture domains, turned on by
  `acacia-import`'s `import-worker-fixtures`.
- `test-audio`: integration-test-only feature enabling `audio`,
  `acacia-audio`, and `acacia-audio-device` for runtime loading checks.

## Testing

- `src/tests/acaciadata_graph/mod.rs`: a reserved `Graph` type without a
  compiler, installed runtime outputs, the action variant, last-good
  preservation, the refused `Graph` output type, a wrong schema, and the
  source asset both passes name.
- `src/tests/compiler_registration.rs`: each domain compiler registers
  only when its package is enabled.
- `tests/integration/graph_animation3d_import.rs` (`animation3d` feature)
  and `tests/integration/graph_audio.rs` (`test-audio` feature): end-to-end
  graph compilation, `AnimationGraph3DLoader` and `SourceGraphLoader`
  runtime round-trips, and invalid graph refusal.
- Steps: `breadth.acacia-graph-import`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`.
- `compiled_domains`, reporting registered compiler domain keys from the
  same registry for host schema declaration checks.
