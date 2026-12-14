# acacia-render-integration

Package: none. Zone: dev.

Hosts cross-package rendering, post-processing, UI overlay, particle dimension,
and shader scene integration suites outside `acacia-acceptance`.

## Responsibilities

- Isolate multi-package render feature combinations behind opt-in package
  features with `default = []`.
- Verify cross-package render pipeline authored-merge ordering, 2D/3D post
  chains, downlevel particle storage buffer limits, and multi-camera shader
  scenes.

## Layout

- `src/lib.rs`: workspace crate root with `#![forbid(unsafe_code)]`.
- `tests/integration/main.rs`: integration harness wiring the 5 moved modules
  (`authored_merge`, `particle_dimensions`, `post_2d_chain`, `post_3d_chain`,
  `shader_scenes`) and referencing external fixture modules from
  `acacia-shader-test-support` (`capture_outputs`, `lighting`, `uniform_sky`).
- `tests/integration/authored_merge/`: authored feature merge ordering tests.
- `tests/integration/particle_dimensions/`: 2D and 3D particle lifecycle and
  downlevel storage buffer validation tests.
- `tests/integration/post_2d_chain.rs` and `post_3d_chain.rs`: authored 2D and
  3D post-processing chain tests.
- `tests/integration/shader_scenes/`: frame streaming, mixed camera jobs and
  UI interleaving, 2D camera jobs/frame, 3D sky/subsurface bindings, and
  render-pass scene validation suites.

## Key types

- Test-only crate; `src/lib.rs` defines no public library types.

## Invariants and decisions

- `default = []`: no optional package features activate by default.
- External shader test fixture modules (`capture_outputs`, `lighting`,
  `uniform_sky`) remain owned by `acacia-shader-test-support` and are included
  via `#[path]` in `tests/integration/main.rs`.
- `[lib]` sets `doctest = false` while keeping library unit tests active.

## Dependencies

- Only `acacia-core` crates and unowned workspace or external utilities are
  unconditional dependencies.
- All engine-package domain crates are optional dependencies gated behind
  package-named features matching `packages.toml`.

## Testing

- Runs per feature combination via
  `cargo test --locked -p acacia-render-integration --test integration --features ...`
  and compiles cleanly under `--all-features`.

## Entry points

- Integration harness: `tests/integration/main.rs`.
