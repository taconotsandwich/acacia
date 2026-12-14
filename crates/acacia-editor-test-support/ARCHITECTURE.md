# acacia-editor-test-support

Shared fixtures for editor tests: one semantic world-authoring scenario
that every editor surface can drive, and feature-gated builders for
worlds, imports, UI documents and 2D assets.

Package: none. Zone: tooling.

## Responsibilities

- Owns `run_world_authoring`, a scenario stated in editor operations
  (create a project, create, select, rename and disable a node, observe),
  so parity tests compare surfaces on the same steps.
- Knows nothing about routes, transports or wire formats: each surface
  writes a `WorldAuthoringDriver` adapter, so a protocol change touches
  the adapter, not the scenario.
- Ships no product code; every engine dependency is optional and behind
  a feature.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `WorldAuthoringDriver`, `run_world_authoring`, `ObservedNode`, `WorldAuthoringObservation`, `CREATED_NODE_NAME`, `RENAMED_NODE_NAME` |
| `projects` | `write_render_project`: an `acacia.toml` with a chosen package list |
| `world_view` | Node-file builders (`test_world`, `node_2d`, `node_3d`, `at`) and `TEST_CAPTURE_TIMEOUT` |
| `import_registry` | `register_outputs`: registers import outputs in an `AssetRegistry` |
| `ui_documents` | `compiled_bytes` and `document`: markup compiled as an import would and projected as a mount would |
| `ui_fixtures` | UI canvases, `drive_preview_ui_systems`, preview hit-test helpers |
| `rendering2d_fixtures` | Loaded and unloaded sprite, atlas and tileset handles built without an importer |

Test-side support: `tests/support/editor_registry.rs` registers enabled
package editors into `EditorRegistry` for consumers that include it via
`#[path]` (`acacia-acceptance` and `acacia-editor-integration`).

## Key types

- `WorldAuthoringDriver`: the operations a surface must provide; its
  `Error` type is the surface's own.
- `WorldAuthoringObservation`: what the scenario saw;
  `WorldAuthoringObservation::expected` is the passing result.

## Invariants and decisions

1. `run_world_authoring` stops at the first driver error and returns it;
   the observation is derived only from what the driver reports.
2. `TEST_CAPTURE_TIMEOUT` bounds a hung capture, not a frame's cost:
   tests share one device, so a readback waits behind other tests' work.

## Dependencies

- Optional: `acacia-core`, `acacia-ecs`, `acacia-node` (`authoring`, no
  default features), `acacia-binary`, `acacia-asset`, `acacia-loader`,
  `acacia-window`, `acacia-render2d`, `acacia-tilemap`, `acacia-ui-core`,
  `acacia-ui-mount`, `acacia-ui-compiler`.
- Dependents: `acacia-editor`, `acacia-editor-host`, `acacia-editor-app`,
  `acacia-editor-mcp`, `acacia-rendering-editor`, `acacia-ui-editor`,
  `acacia-lighting2d-editor`, `acacia-editor-integration` and
  `acacia-acceptance`; `acacia-editor`'s `control_parity` test runs the
  scenario directly and over NDJSON.

## Features

- `world-view`, `import-fixtures`, `ui-fixtures`,
  `rendering2d-fixtures` and `tilemap-fixtures` each compile one module
  and its dependencies; `acacia-editor-host`'s `test-support` turns on
  `world-view`.

## Testing

- `tests/integration/main.rs` runs the scenario against a recording
  driver: call order and arguments, flags derived from observations, and
  error propagation at each step.
- Step: `breadth.acacia-editor-test-support`.

## Entry points

- `run_world_authoring` and the fixture functions.
