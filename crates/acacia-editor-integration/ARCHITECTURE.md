# acacia-editor-integration

Cross-package integration tests for the Acacia editor, play sessions,
inspection, authored C# scripting, and GPU rendering workflows.

Package: none. Zone: dev.

## Responsibilities

- Exercises cross-package editor, play backend, CoreCLR host, and GPU frame
  contracts across optional engine and editor packages.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Empty library target keeping Cargo library checks active |
| `build.rs` | Exports `acacia_*` symbols on Linux for CoreCLR P/Invoke tests |
| `tests/integration/main.rs` | Integration harness gating each suite by package features |

## Key types

None.

## Invariants and decisions

1. Holds no library API and enables no optional engine package in its
   `default` feature so unconditional dependencies stay within required
   packages.
2. Editor, GPU, and domain crates are optional dependencies turned on by
   package-mirroring and workflow features, matching Cargo's lack of
   optional dev-dependencies.
3. On Linux, `build.rs` exports `acacia_*` dynamic symbols from test
   executables for in-process CoreCLR hosts.

## Dependencies

- Unconditional runtime/core crates: `acacia-app`, `acacia-asset`,
  `acacia-binary`, `acacia-core`, `acacia-ecs`, `acacia-editor-protocol`,
  `acacia-events`, `acacia-inspection`, `acacia-loader`, `acacia-native-libs`,
  `acacia-node`, `acacia-paths`, `acacia-runtime`, `acacia-script-cs`,
  `acacia-script-fields`, `acacia-script-rs`, `acacia-script-time`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `glam`.
- Optional domain, editor, and test-support crates enabled by feature.
- Test-only dev-dependencies: `acacia-api-desc`, `acacia-api-manifest`,
  `acacia-engine-identity`, `acacia-engine-packages`, `acacia-project`,
  `acacia-value`, `insta`, `serde`, `serde_json`, `tempfile`, `toml`,
  `toml_edit`, `uuid`, `xxhash-rust`.
- No dependents.

## Features

- Package features match the catalog package identifiers and forward to
  `acacia-runtime`, `acacia-editor-manifest`, `acacia-editor-shaders`, and
  optional domain and editor dependencies.
- `package-parity`, `project-tests`, `inspection-test-support`, and
  `import-worker-fixtures`: enable editor test-support, manifest, host, and
  capture capabilities needed by multi-package suites.

## Testing

- One integration test target, `tests/integration/main.rs`.
- `src/lib.rs` sets `doctest = false`.

## Entry points

None.
