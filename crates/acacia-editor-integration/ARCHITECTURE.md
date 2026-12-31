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
| `tests/integration/main.rs` | Integration harness gating each suite and sharing `editor_registry` |
| `tests/integration/animation3d_rendering3d` | Animation panel 3D clip pose and IK asset preview suites |
| `tests/integration/audio_play` | Audio in Play alongside input and Game View rendering |
| `tests/integration/auto_tile_parity.rs` | CoreCLR 2D/3D C# auto-tile runtime parity against Rust `TileData.Query` |
| `tests/integration/behavior_authored.rs` | Graphs authored from the editor schema run by a C# `AgentBrain` under CoreCLR, through the `acacia-behavior-ffi` lifecycle fixture it mounts; the graph assets that fixture checks in, compiled again and compared; native tasks beside the C# ones, the targets a script binds for them, and the release of the sprite playback one holds, on the clip fixture mounted from `acacia-behavior-animation` |
| `tests/integration/core_vertical.rs` | Runtime and authoring vertical slice across audio, input, 3D physics, and 3D rendering |
| `tests/integration/editor_physics3d` | Live 3D physics authoring, clock stepping, and enter hooks |
| `tests/integration/editor_rendering_dimensions` | 2D/3D camera asset fields, rows, renderers, and live targets; the 3D lights' optional shadow bias rows; new renderer and feature assets compile to the defaults their packages register |
| `tests/integration/editor_section_enable.rs` | Authoring component section enable/disable round-trips |
| `tests/integration/editor_tweening.rs` | Tween runtime setup in Play |
| `tests/integration/editor_ux_snapshots` | Editor host UX contract `insta` snapshots and `.snap` fixtures |
| `tests/integration/editor_workflows` | Editor host asset, script, job, and instance workflows |
| `tests/integration/graph_animation3d` | Graph panel 3D animation authoring and Animation preview suites |
| `tests/integration/inspection` | Runtime and IPC inspection sessions (behavior, UI, animation, and Play live state on the Graph panel) |
| `tests/integration/managed_play` | In-process CoreCLR 3D Play input and runtime API probes |
| `tests/integration/package_parity.rs` | Player-vs-Play package and dimension descriptor parity; scaffolded settings files load into the engine and into the C# classes; every component the editor adds or resets stores the defaults it declares and nothing else |
| `tests/integration/package_windows` | Linked package editor windows, milestones, and Play-child inspection |
| `tests/integration/project_frames` | Player-vs-Play frame capture parity |
| `tests/integration/render_frame` | Game View, camera effects, sky, water, readiness, and parity frames |
| `tests/integration/rendered_geometry` | Offscreen geometry frames, activity layers, and FBX imports |
| `tests/integration/runtime_capture.rs` | Offscreen capture with `acacia-test` and Rust scripting |
| `tests/integration/runtime_configuration.rs` | Package feature configuration parity in runtime and Play |
| `tests/integration/runtime_hydration.rs` | Scene lighting and camera hydration parity on startup |
| `tests/integration/shell_inspector.rs` | Editor shell inspector component picker and Y Sort folding |
| `tests/integration/terrain_point_overlay` | Terrain 2D point overlay in the editor shell |
| `tests/integration/terrain_shape_tool` | Terrain 2D shape tool and outline editing in World View |
| `tests/integration/tilemap_palette.rs` | Shared tilemap palette overlay scrolling, auto-tile controls, and brush activation |
| `tests/integration/timeline_animation3d` | Timeline selection exclusion and scrub preview rules with 3D clips |
| `tests/integration/ui_ux_snapshots` | UI document route, structure, and style UX `insta` snapshots |
| `tests/integration/ui_video_source.rs` | UI authoring markup, component expansion, and `<video>` element compilation |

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
4. Editor registry setup reuses `acacia-editor-test-support` via `#[path]`
   instead of duplicating registrations or introducing cyclic editor
   dependencies.

## Dependencies

- Unconditional runtime/core crates: `acacia-app`, `acacia-asset`,
  `acacia-binary`, `acacia-core`, `acacia-ecs`, `acacia-editor-protocol`,
  `acacia-events`, `acacia-inspection`, `acacia-loader`, `acacia-native-libs`,
  `acacia-node`, `acacia-paths`, `acacia-runtime`, `acacia-script-cs`,
  `acacia-script-fields`, `acacia-script-host`, `acacia-script-time`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `glam`.
- Optional domain, editor, and test-support crates enabled by feature.
- Test-only dev-dependencies: `acacia-api-desc`, `acacia-api-manifest`,
  `acacia-engine-identity`, `acacia-engine-packages`, `acacia-project`,
  `acacia-scripting-build`, `acacia-value`, `base64`, `insta`, `pollster`,
  `serde`, `serde_json`, `tempfile`, `toml`, `toml_edit`, `uuid`,
  `xxhash-rust`.
- No dependents.

## Features

- Package features match the catalog package identifiers and forward to
  `acacia-runtime`, `acacia-editor-manifest`, `acacia-editor-shaders`,
  optional domain and editor dependencies, `acacia-graph-editor?/animation2d`
  and `acacia-graph-editor?/rendering3d`.
- `package-parity`, `project-tests`, `inspection-test-support`,
  `import-worker-fixtures`, and `editor-shell`: enable editor test-support,
  manifest, host, shell UI/app plugins, and capture capabilities needed by
  multi-package suites.

## Testing

- One integration test target, `tests/integration/main.rs`, hosting
  twenty-nine feature-gated suites.
- `src/lib.rs` sets `doctest = false`.
- Verifier coverage spans `breadth.acacia-editor-integration`,
  `breadth.acacia-editor-integration.core-vertical`,
  `breadth.acacia-editor-integration.headless`, and
  `breadth.acacia-editor-integration.shell` in
  `crates/acacia-dev-catalog/src/rows/breadth/policy.tsv`, fixture-backed
  `editor.integration-*` steps in `.config/just/verify/editor.just`,
  GPU `gpu.integration-*` steps in `.config/just/verify/gpu-project.just`,
  and CoreCLR `coreclr.editor-*` steps in `.config/just/verify/coreclr.just`.

## Entry points

None.
