# acacia-behavior-editor

The editor side of the `acacia-behavior` package: links `acacia-behavior`
with its `inspection` feature into the editor image so a play session can
inspect and force behavior brains, and with `graph` provides the Behavior
Graph schema and Behavior Inspector window.

Package: `acacia-behavior`. Zone: tooling.

## Responsibilities

- Gives the editor's package list a `register` for the package; it adds
  nothing to the `EditorRegistry`.
- Links the behavior inspection provider into the editor, and with
  `runtime` links `acacia-editor-runtime`, the play backend that serves it.
- Lists the animation tasks of the open project's engine packages in the
  Behavior Graph palette beside the project's own.
- Holds the `BehaviorGraph` schema provider, `BehaviorInspector` window and
  `GraphLiveAdapter` registration in `GRAPH_LIVE_ADAPTERS` behind the
  `graph` feature, reusing `inspector_lines` and `live` from
  `acacia-graph-editor`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, empty, and `graph` re-exports |
| `behavior` | `BehaviorGraph`: `graph_schema` provider for `acacia.behavior` |
| `behavior_inspector` | `BehaviorInspector` window and `BehaviorInspection` model (document in `editor-assets/behavior-inspector.html`, compiled by `build.rs`) |
| `graph_live` | `GraphLiveAdapter` registered in `GRAPH_LIVE_ADAPTERS` (`graph`), mapping `BehaviorRecord` captures onto Graph panel overlays |

## Key types

- `BehaviorGraph`: `graph_schema` provider for `acacia.behavior` (`graph`).
- `BehaviorInspection`, `BehaviorInspectorError`: the Behavior Inspector
  model and errors (`graph`).
- The runtime inspection types it links are `acacia-behavior`'s `inspection`
  module.

## Invariants and decisions

1. `acacia-editor-runtime` is kept for linking when `runtime` is enabled, so
   `[package.metadata.cargo-machete]` lists it as ignored.
2. Inspection only reaches a brain through `InspectionTransport` in an
   active play session; a request naming another session is refused as
   `StaleSession`.
3. `BehaviorGraph` rereads the project's task catalog and its manifest on
   every call. `acacia_behavior_animation::task_types` picks the engine
   tasks from the packages the manifest enables, as it does for the world
   the game runs, so the palette and the graph check match the game before
   its scripts are built too. With no project open every engine task is
   offered. A manifest that cannot be read is reported as
   `behavior.project_manifest_broken`, and no task is refused for it.
4. `BehaviorInspection` reads only through editor routes, so the panel, a
   piped session and a test get the same answers; a row read at an older
   revision moves nothing.

## Dependencies

- `acacia-editor-protocol`, `acacia-behavior` (`inspection`, no default
  features); `runtime` adds `acacia-editor-runtime`; `graph` adds
  `acacia-behavior/graph-authoring`, `acacia-behavior-animation`
  (`graph-authoring`), `acacia-binary` (`typed-payload-encoding`),
  `acacia-editor-rs` (`graph`), `acacia-graph`, `acacia-graph-editor`
  (`inspector`), `acacia-inspection`, `acacia-paths`, `acacia-project` (the
  packages of the open project), `acacia-script-rs`, `base64`, `linkme`,
  `serde_json`, `thiserror`, `uuid`, and `acacia-editor-build` to build.
- Dependents: `acacia-editor-app` (`editor-package-acacia-behavior`, with
  `graph` enabled by `acacia-graph`).

## Features

- `runtime`: links `acacia-editor-runtime`; the integration test needs it.
- `graph`: enables `BehaviorGraph` and `BehaviorInspector` and forwards
  `acacia-graph-editor/behavior` (turned on when `acacia-graph` is enabled
  in `acacia-editor-app` or `acacia-editor-integration`).
- `animation2d`, `animation3d`: with `graph`, list the tasks of that
  animation package; the package turns its feature on.

## Testing

- `src/tests/behavior.rs` (needs `graph`, `animation2d` and
  `animation3d`): the engine tasks the schema offers and the graph check
  accepts, by the packages of the open project and with none open.
- `src/tests/behavior_inspector.rs` and `src/graph_live.rs` (need `graph`):
  the Behavior Inspector model, routes, and live-state adapter mapping.
- `tests/integration/main.rs` (needs `runtime`): the image links the
  behavior inspection provider, and an editor play session captures a
  brain record and forces a condition through `InspectionTransport`.
- Steps: `breadth.acacia-behavior-editor` (feature `runtime`);
  `breadth.acacia-behavior-editor.graph` (features `graph`, `animation2d`
  and `animation3d`), the library tests.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`.
- `open_behavior_inspector`, the Window menu item of the Behavior Inspector
  (`graph`).
