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
| `tests/integration/main.rs` | Integration harness gating each suite by package features |
| `tests/integration/world_view_rendering2d_environment3d` | 2D viewport skybox parity against 3D sky capture |
| `tests/integration/world_view_rendering2d_post` | 2D scene view isolation from 3D post-processing |
| `tests/integration/world_view_rendering2d_ui` | 2D UI canvas picking, moves in place, camera alignment, stages, and imports |
| `tests/integration/world_view_rendering3d_animation3d` | Animation asset hydration and fragment loading in 3D viewports |
| `tests/integration/world_view_rendering3d_ui` | 3D viewport navigation and guide interactions with UI active |
| `tests/integration/world_view_rendering_dimensions` | Cross-dimension 2D/3D viewport isolation and picking parity |
| `tests/integration/world_view_rendering_navigation3d` | 3D navmesh debug overlay rendering in World View |
| `tests/integration/world_view_rendering_rendering2d` | 2D sprite capture, moves in place, gizmos, camera, and picking in World View |
| `tests/integration/world_view_rendering_terrain2d` | 2D terrain surface rendering and shape picking in World View |
| `tests/integration/world_view_rendering_terrain3d` | 3D terrain rendering, moves in place, targeted tile refresh, idle change stamps, streaming source, and picking in World View |
| `tests/integration/world_view_rendering_tilemap` | 2D tilemap tile picking in World View |
| `tests/integration/world_view_rendering_tilemap3d` | 3D tilemap viewport rendering, moves in place, and asset hydration |
| `tests/integration/world_view_rendering_ui` | World View UI preview, import reload, and runtime UI display |
| `tests/integration/world_view_tilemap_rendering3d` | 2D tilemap sprite atlas counts inside 3D World View scenes |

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

- Unconditional (`acacia-core` and workspace): `acacia-app`, `acacia-asset`,
  `acacia-binary`, `acacia-core`, `acacia-ecs`, `acacia-editor-protocol`,
  `acacia-image`, `acacia-loader`, `acacia-node`, `glam`, `tempfile`,
  `toml`, `uuid`.
- Optional domain and editor crates enabled by feature:
  `acacia-animation3d`, `acacia-animation3d-editor`, `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-shaders`,
  `acacia-editor-test-support`, `acacia-environment`,
  `acacia-environment-editor`, `acacia-gizmos`, `acacia-gpu`, `acacia-mesh`,
  `acacia-navigation`, `acacia-navigation-core-editor`,
  `acacia-navigation3d`, `acacia-navigation3d-editor`, `acacia-render`,
  `acacia-render2d`, `acacia-render3d`, `acacia-rendering-editor`,
  `acacia-rendering2d-editor`, `acacia-rendering3d-editor`, `acacia-rhi`,
  `acacia-shader`, `acacia-shader-aot`, `acacia-spline`,
  `acacia-terrain2d`, `acacia-terrain2d-editor`, `acacia-terrain`,
  `acacia-terrain3d-editor`, `acacia-tilemap`,
  `acacia-tilemap3d`, `acacia-tilemap3d-editor`, `acacia-tilemap2d-editor`,
  `acacia-ui-editor`, `acacia-ui-mount`, `acacia-ui-paint`,
  `acacia-window`.
- No dependents.

## Features

- `acacia-rendering`: enables the base World View viewport host and
  rendering editor crates (`acacia-editor`, `acacia-editor-host`,
  `acacia-editor-shaders`, `acacia-editor-test-support`, `acacia-gizmos`,
  `acacia-gpu`, `acacia-render`, `acacia-rendering-editor`, `acacia-rhi`,
  `acacia-shader`, `acacia-shader-aot`, `acacia-window`).
- `acacia-rendering2d`: implies `acacia-rendering` and enables 2D
  rendering, `acacia-rendering2d-editor`, and 2D fixtures.
- `acacia-post`: implies `acacia-rendering` and enables World View
  post-processing shaders and test support.
- `acacia-rendering3d`: implies `acacia-rendering` and `acacia-post` and
  enables 3D rendering crates (`acacia-mesh`, `acacia-render3d`) and
  `acacia-rendering3d-editor`.
- `acacia-environment3d`: implies `acacia-rendering3d` and enables
  `acacia-environment` and `acacia-environment-editor`.
- `acacia-ui`: enables `acacia-ui-editor`,
  `acacia-ui-mount`, `acacia-ui-paint`, and `acacia-window`, forwarding
  UI support to active rendering crates.
- `acacia-animation3d`: enables `acacia-animation3d` and
  `acacia-animation3d-editor`, forwarding rendering3d test support when
  active.
- `acacia-navigation3d`: enables `acacia-navigation`,
  `acacia-navigation-core-editor`, `acacia-navigation3d`, and
  `acacia-navigation3d-editor`, forwarding World View navigation support.
- `acacia-terrain2d`: implies `acacia-rendering2d` and enables
  `acacia-spline`, `acacia-terrain2d` and `acacia-terrain2d-editor`.
- `acacia-terrain3d`: implies `acacia-rendering3d` and enables
  `acacia-terrain` (`terrain3d`, `render-3d`, `authoring`) and
  `acacia-terrain3d-editor` (`routes`, `host`, `world-view`).
- `acacia-tilemap`: implies `acacia-rendering2d` and enables
  `acacia-tilemap`, `acacia-tilemap2d-editor`, and 2D tilemap fixtures.
- `acacia-tilemap3d`: implies `acacia-rendering3d` and enables
  `acacia-tilemap3d` (`render-3d`) and `acacia-tilemap3d-editor`.

## Testing

- One integration test target, `tests/integration/main.rs`, hosting
  fourteen feature-gated World View suites across CPU and GPU tests,
  with library doctests disabled (`doctest = false`).
- Steps: `breadth.acacia-world-view-integration`,
  `gpu.world-view-rendering-ui`, `gpu.world-view-rendering2d`,
  `gpu.world-view-rendering2d-ui`, `gpu.world-view-rendering2d-post`,
  `gpu.world-view-rendering2d-environment3d`,
  `gpu.world-view-rendering-dimensions`, `gpu.world-view-rendering-terrain2d`,
  `gpu.world-view-rendering-terrain3d`,
  `gpu.world-view-rendering-navigation3d`, `gpu.world-view-rendering-tilemap`,
  `gpu.world-view-rendering-tilemap3d`, `gpu.world-view-tilemap-rendering3d`.

## Entry points

None.
