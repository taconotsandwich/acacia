# acacia-physics-integration

Cross-package CPU integration tests for Acacia physics, navigation,
terrain, tilemaps, 3D animation ragdolls, and water buoyancy.

Package: none. Zone: dev.

## Responsibilities

- Exercises cross-package interactions between runtime simulation domains
  without GPU adapters, editors, or managed scripting hosts.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Empty library target keeping Cargo library checks active |
| `tests/integration/main.rs` | Integration harness gating each suite by package features |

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
- Optional domain crates enabled by feature: `acacia-animation3d`,
  `acacia-navigation`, `acacia-navigation2d`, `acacia-navigation3d`,
  `acacia-physics2d`, `acacia-physics2d-rapier`, `acacia-physics3d`,
  `acacia-physics3d-rapier`, `acacia-render2d`, `acacia-terrain`,
  `acacia-tilemap`, `acacia-water`.
- No dependents.

## Features

- `acacia-animation3d`: enables `acacia-animation3d` (`runtime`).
- `acacia-navigation2d`, `acacia-navigation3d`: enable `acacia-navigation`
  and the dimension's navigation crate (`acacia-navigation2d` forwards
  `acacia-tilemap?/navigation-2d`).
- `acacia-physics2d`: enables `acacia-physics2d` and
  `acacia-physics2d-rapier`, weakly forwarding `physics-2d` to
  `acacia-navigation2d`, `acacia-terrain`, and `acacia-tilemap`.
- `acacia-physics3d`: enables `acacia-physics3d` and
  `acacia-physics3d-rapier`, weakly forwarding `physics` to
  `acacia-animation3d`, `physics-3d` to `acacia-tilemap`, and `physics-3d`
  to `acacia-water`.
- `acacia-terrain2d`: enables `acacia-terrain` (`terrain2d`).
- `acacia-tilemap`: enables `acacia-render2d` (`asset-data`) and
  `acacia-tilemap` (`tilemap2d`).
- `acacia-tilemap3d`: enables `acacia-tilemap` (`tilemap3d`).
- `acacia-water`: enables `acacia-water` (`runtime`).

## Testing

- One integration test target, `tests/integration/main.rs`.
- `src/lib.rs` sets `test = false` and `doctest = false`.

## Entry points

None.
