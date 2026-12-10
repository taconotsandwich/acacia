# acacia-vfx-shader-aot

Build-tool library that declares the particle shaders of `acacia-vfx` as
a shader group for player and editor bakes, and hosts the GPU tests that
need them baked: CPU/GPU parity, depth collision, drawing.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Registers one `ShaderGroup`, `acacia-vfx`, over
  `acacia_vfx::unstable::SHADER_VARIANT_SETS`, selected by either
  particle package, since `acacia-vfx` serves both.
- Owns the device tests that check the GPU kernels against the CPU
  backend; the simulation is described in `crates/acacia-vfx/ARCHITECTURE.md`.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `SHADER_GROUPS` and `register` |
| `src/tests/` | Bake, emit and selection tests of the group |
| `tests/integration/vfx_particles` | 3D parity, one world per backend with the same effect and seed; `conformance` and `draw` |
| `tests/integration/vfx_particles_2d.rs` | 2D parity: planar shapes, in-plane curl noise, rotation about `+Z` |
| `tests/integration/vfx_depth_collision.rs` | GPU particles bouncing on scene depth |
| `tests/integration/vfx_fixture.rs`, `tests/integration/vfx_parity_shared.rs` | `bare_vfx_app`; the parity library, step and tolerances |

## Key types

- `SHADER_GROUPS`: the group; its `requires` is one clause naming both.

## Invariants and decisions

1. The group bakes the eight particle sets (nine variants) whichever
   particle packages are enabled, and never enters a shipped runtime
   graph (`absent_from_shipped_runtime_graph` in `acacia-shader-aot`).
2. Parity compares the GPU pool, read back through
   `acacia_vfx::unstable::run_gpu_particles`, against the CPU emitter:
   live counts exactly, particle state within float tolerance.

## Dependencies

- `acacia-shader-groups`, `acacia-vfx` (`shader-authoring`); the features
  add the particle crate and, for 3D, the renderer crates of the fixture.
- Dependents: `acacia-build`, `acacia-editor-shaders`, `acacia-acceptance`.

## Features

- `acacia-particles2d`, `acacia-particles3d`: compile the 2D or 3D GPU
  tests; no crate turns them on, only the steps below.

## Testing

- Steps: `breadth.acacia-vfx-shader-aot` (`src/tests/`); `gpu.particle-parity`,
  `gpu.particle-parity-2d`, `gpu.vfx-depth-collision` by module prefix.

## Entry points

- `register`, called from `crates/acacia-build/src/package_shaders.rs`
  and `crates/acacia-editor-shaders/package_shaders.rs`.
