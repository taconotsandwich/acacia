# acacia-physics-integration

Cross-package CPU integration tests for Acacia physics, navigation,
terrain, tilemaps, 3D animation ragdolls, water buoyancy, and audio
geometry.

Package: none. Zone: dev.

## Responsibilities

- Exercises cross-package interactions between runtime simulation domains
  without GPU adapters, editors, or managed scripting hosts.
- Counts what floating bodies cost a game (`water-buoyancy` in
  `benchmarks.toml`), which takes both the water and the solver.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Empty library target keeping Cargo library checks active |
| `tests/integration/main.rs` | Integration harness gating each suite by package features |
| `tests/integration/animation_physics3d` | Ragdoll activation, transitions, and 3D animation-physics coupling (root, `activity`, `transitions`) |
| `tests/integration/audio_geometry.rs` | Audio occlusion from 2D and 3D physics colliders: layer filters, triggers and occlusion state |
| `tests/integration/audio_surfaces.rs` | Audio surface parameters read from 2D and 3D physics colliders |
| `tests/integration/navigation2d_physics2d.rs` | 2D tilemap colliders blocking a static-parent XY navmesh |
| `tests/integration/navigation_dimensions.rs` | Coexistence and isolated agent cleanup across 2D and 3D navigation |
| `tests/integration/physics2d3d_parallel.rs` | 2D and 3D physics plugins stepping independently in one `App`, each world holding only its own bodies |
| `tests/integration/terrain2d_physics2d.rs` | 2D terrain collider generation and child-terrain edit sync |
| `tests/integration/tilemap3d_physics3d.rs` | 3D tilemap chunk trimesh colliders and runtime cell erasure |
| `tests/integration/tilemap_physics2d.rs` | 2D tilemap greedy collider merging, edits, and compound bodies |
| `benches/water_buoyancy.rs` | `water-buoyancy`: frames of rafts on an ocean, and of the same rafts falling without buoyancy |
| `tests/integration/water_physics3d.rs` | Archimedes buoyancy equilibrium, sinking, first-step damping, and righting torque |

## Key types

None.

## Invariants and decisions

1. Holds no library API and enables no optional engine package in its
   `default` feature so no unconditional dependency leaks outside
   `acacia-core`.
2. Domain crates are optional dependencies turned on by
   package-mirroring features, matching Cargo's lack of optional
   dev-dependencies.
3. No test here touches GPU rendering, editors, or managed hosts; every
   module runs headless on CPU.

## Dependencies

- Unconditional (`acacia-core` package): `acacia-app`, `acacia-core`,
  `acacia-ecs`, `acacia-loader`, `acacia-node`, `glam`.
- Optional domain crates enabled by feature: `acacia-animation-core`,
  `acacia-animation3d`, `acacia-audio`, `acacia-curve`,
  `acacia-navigation`, `acacia-navigation2d`, `acacia-navigation3d`,
  `acacia-physics2d`, `acacia-physics2d-rapier`, `acacia-physics3d`,
  `acacia-physics3d-rapier`, `acacia-render2d`, `acacia-spline`,
  `acacia-terrain2d`, `acacia-tilemap`, `acacia-tilemap3d`, `acacia-water`.
- `[dev-dependencies]`: `acacia-benchmark-support` and `criterion`, for the
  benchmark.
- No dependents.

## Features

- `acacia-animation3d`: enables `acacia-animation-core` and
  `acacia-animation3d` (`runtime`, and `authoring` so the ragdoll tests
  build their mappings in code).
- `acacia-audio`: enables `acacia-audio`; the physics features weakly
  forward their dimension and `physics-2d` or `physics-3d` to it.
- `acacia-navigation2d`, `acacia-navigation3d`: enable `acacia-navigation`
  and the dimension's navigation crate (`acacia-navigation2d` forwards
  `acacia-tilemap?/navigation-2d`).
- `acacia-physics2d`: enables `acacia-physics2d` and
  `acacia-physics2d-rapier`, weakly forwarding `physics-2d` to
  `acacia-navigation2d`, `acacia-terrain2d`, and `acacia-tilemap`.
- `acacia-physics3d`: enables `acacia-physics3d` and
  `acacia-physics3d-rapier`, weakly forwarding `physics` to
  `acacia-animation-core` and `acacia-animation3d`, `physics-3d` to
  `acacia-tilemap3d`, and `physics-3d` to `acacia-water`.
- `acacia-terrain2d`: enables `acacia-terrain2d` and `acacia-spline`.
- `acacia-tilemap`: enables `acacia-render2d` (`asset-data`) and
  `acacia-tilemap` (`tilemap2d`).
- `acacia-tilemap3d`: enables `acacia-tilemap3d` (default features off).
- `acacia-water`: enables `acacia-water` (`runtime`).

## Testing

- One integration test target, `tests/integration/main.rs`, hosting ten
  feature-gated suites: `animation_physics3d`, `audio_geometry`,
  `audio_surfaces`, `navigation2d_physics2d`, `navigation_dimensions`,
  `physics2d3d_parallel`, `terrain2d_physics2d`, `tilemap3d_physics3d`,
  `tilemap_physics2d`, and `water_physics3d`.
- `src/lib.rs` sets `doctest = false`.
- Steps: `breadth.acacia-physics-integration`, and
  `formal.reachability.benchmark-workloads`, which compiles the benchmark.

## Entry points

None.
