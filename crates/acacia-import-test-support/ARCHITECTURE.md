# acacia-import-test-support

Builders for the import requests that importer tests need: a fully
identified `ImportExecuteRequest` and a minimal `ImportAnalyzeRequest`,
without running the asset pipeline.

Package: none. Zone: dev.

## Responsibilities

- Builds execute requests with project asset keys, content hashes and
  a full `ImportActionIdentity`, so importers run on a valid request in
  unit tests.
- Is used only as a dev-dependency by importer crates and
  `acacia-acceptance`; it ships in no product. The crate forbids
  `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `lib.rs` | `test_execute_request`: turns an importer, an analyze request and its `ImportAnalysis` into the matching execute request |
| `requests` | `execute_request` and `execute_request_for` (a fixture importer identity, no secondary inputs), `analyze_request` (empty settings, default target) |

## Key types

None; the crate holds only functions over `acacia-asset` types.

## Invariants and decisions

1. `test_execute_request` carries over the analysis's source inputs,
   claimed sources, asset dependencies with their references, and the
   action variant, so a test exercises the same identity an analysis
   would register.
2. Every source input must be absolute and inside the asset root; it
   gets a project key under assets and is hashed only when it exists,
   so a missing claimed source does not fail the request.
3. `execute_request_for` canonicalizes source and asset root and
   requires the source to sit below the root, with forward slashes in
   its key on every platform.
4. Misuse panics: these are test helpers, not fallible APIs.

## Dependencies

- `acacia-asset` (`authoring`) for the request and identity types,
  `acacia-core` for `AssetId`.
- Dependents (all dev-only): `acacia-import`, `acacia-import-core`,
  the format importers (`acacia-gltf`, `acacia-fbx`, `acacia-obj`) and
  the domain import crates, and `acacia-acceptance`.

## Testing

- `src/tests/lib/` checks hashing of primary and secondary sources,
  dependency references and importer identity, rejection of a source
  outside the asset root, and an unhashed missing claimed source.
- Steps: `breadth.acacia-import-test-support`.

## Entry points

None.
