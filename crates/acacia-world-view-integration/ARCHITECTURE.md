# acacia-world-view-integration

Cross-package CPU and GPU integration tests for Acacia World View
editor viewports across rendering, environment, post-processing, UI,
navigation, terrain, tilemaps, and 3D animation.

Package: none. Zone: dev.

## Responsibilities

- Exercises cross-package World View editor viewport interactions across
  rendering dimensions and domain editors without managed scripting or
  project-suite scaffolding.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Empty library target keeping Cargo library checks active |
| `tests/integration/main.rs` | Integration harness gating suites by package features |

## Key types

None.

## Invariants and decisions

1. Holds no library API and enables no optional engine package in its
   `default` feature so no unconditional dependency leaks outside
   `acacia-core`.
2. Domain, rendering, and editor crates are optional dependencies turned
   on by package-mirroring features, matching Cargo's lack of optional
   dev-dependencies.

## Dependencies

- Unconditional (`acacia-core` and workspace): `acacia-app`,
  `acacia-asset`, `acacia-binary`, `acacia-core`, `acacia-ecs`,
  `acacia-editor-protocol`, `acacia-image`, `acacia-loader`,
  `acacia-node`, `glam`, `tempfile`, `toml`, `uuid`.
- Optional domain and editor crates enabled by feature:
  `acacia-animation3d`, `acacia-animation3d-editor`, `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-shaders`,
  `acacia-editor-test-support`, `acacia-environment`,
  `acacia-environment3d-editor`, `acacia-gizmos`, `acacia-mesh`,
  `acacia-navigation`, `acacia-navigation-core-editor`,
  `acacia-navigation3d`, `acacia-navigation3d-editor`, `acacia-render`,
  `acacia-render2d`, `acacia-render3d`, `acacia-rendering-editor`,
  `acacia-rendering2d-editor`, `acacia-rendering3d-editor`,
  `acacia-terrain`, `acacia-terrain-editor`, `acacia-tilemap`,
  `acacia-tilemap-editor`, `acacia-tilemap2d-editor`, `acacia-ui-core`,
  `acacia-ui-editor`, `acacia-ui-mount`, `acacia-ui-paint`,
  `acacia-window`.
- No dependents.

## Features

- `acacia-rendering`: enables the base World View viewport host and
  rendering editor crates (`acacia-editor`, `acacia-editor-host`,
  `acacia-editor-shaders`, `acacia-editor-test-support`, `acacia-gizmos`,
  `acacia-render`, `acacia-rendering-editor`,
  `acacia-rendering3d-editor`, `acacia-window`).
- `acacia-rendering2d`: implies `acacia-rendering` and enables 2D
  rendering, `acacia-rendering2d-editor`, and 2D fixtures.
- `acacia-post`: implies `acacia-rendering` and enables World View
  post-processing shaders and test support.
- `acacia-rendering3d`: implies `acacia-rendering` and `acacia-post` and
  enables 3D rendering crates (`acacia-mesh`, `acacia-render3d`).
- `acacia-environment3d`: implies `acacia-rendering3d` and enables
  `acacia-environment` and `acacia-environment3d-editor`.
- `acacia-ui`: enables `acacia-ui-core`, `acacia-ui-editor`,
  `acacia-ui-mount`, `acacia-ui-paint`, and `acacia-window`, forwarding
  UI support to active rendering crates.
- `acacia-animation3d`: enables `acacia-animation3d` and
  `acacia-animation3d-editor`, forwarding rendering3d test support when
  active.
- `acacia-navigation3d`: enables `acacia-navigation`,
  `acacia-navigation-core-editor`, `acacia-navigation3d`, and
  `acacia-navigation3d-editor`, forwarding World View navigation support.
- `acacia-terrain2d`: implies `acacia-rendering2d` and enables
  `acacia-terrain` and `acacia-terrain-editor`.
- `acacia-tilemap`: implies `acacia-rendering2d` and enables
  `acacia-tilemap`, `acacia-tilemap2d-editor`, and 2D tilemap fixtures.
- `acacia-tilemap3d`: implies `acacia-rendering3d` and enables
  `acacia-tilemap` (`tilemap3d`) and `acacia-tilemap-editor`.

## Testing

- One integration test target, `tests/integration/main.rs`, with library
  doctests disabled (`doctest = false`).

## Entry points

None.
