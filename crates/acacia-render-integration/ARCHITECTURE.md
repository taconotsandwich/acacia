# acacia-render-integration

Package: none. Zone: dev.

Hosts cross-package rendering, post-processing, UI overlay, particle dimension,
and shader scene integration suites outside `acacia-acceptance`.

## Responsibilities

- Isolate multi-package render feature combinations behind opt-in package
  features with `default = []`.
- Exercise cross-domain rendering pipelines without forcing engine or
  single-package test targets to link unrelated render crates.

## Layout

- `src/lib.rs`: workspace crate root with `#![forbid(unsafe_code)]`.
- `tests/integration/main.rs`: integration test harness entry point.

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `lighting`,
  `uniform_sky`) remain owned by `acacia-shader-test-support` and are not
  duplicated here.
- `[lib]` sets `doctest = false` while keeping library unit tests active.

## Dependencies

- Only `acacia-core` crates and unowned workspace or external utilities are
  unconditional dependencies.
- All engine-package domain crates are optional dependencies gated behind
  package-named features matching `packages.toml`.

## Testing

- Runs per feature combination via `cargo test --locked -p acacia-render-integration`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
