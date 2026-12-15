# acacia-graph-view-ui

Shows a baked `GraphView` in a game: projects the asset and its view
state into a fixed Acacia UI template on a `UiCanvas`, and turns hover,
click and scroll on it into view-state changes. `acacia` re-exports it as
`acacia::graph`.

Package: `acacia-graph`. Zone: runtime.

## Responsibilities

- Owns `GraphViewUiPlugin`, the `GraphViewUi` component and
  `GraphViewUiBundle`, the projection (`project_graph_view`) and the
  `GraphViewer` node descriptor for authored scenes.
- Presentation only: no graph source parser, topology edit, encoder,
  persistence, scripting or FFI surface.

## Layout

| Module | Responsibility |
|---|---|
| `component` | `GraphViewUi` (the compiled template handle, element identities, the interactive switch) and `GraphViewUiBundle` |
| `projection` | `project_graph_view` and `GraphViewUiProjection`: keyed records for the `elements`, `edges`, `variables`, `groups` and `notes` collections, applied to a mounted instance; per-kind records in `src/projection/node.rs` and `src/projection/edge.rs`, state classes and telemetry fields in `src/projection/telemetry.rs`, numeric geometry and accent channel fields in `src/projection/style.rs` |
| `system` | `GraphViewUiPlugin` and `graph_view_ui_system`: projection and interaction each `Update` |
| `node_descriptor` | `register_graph_view_descriptor`: the `GraphViewer` scene component |
| `assets/graph-view.html`, `assets/graph-view.css` | The template; `build.rs` compiles it with `acacia-ui-compiler` into `graph-view.uic`, which the crate embeds |

## Key types

- `GraphViewUi`: binds its entity's `UiCanvas` to the embedded template
  and maps mounted element handles back to `GraphViewElementId`s.
- `GraphViewUiProjection`: one frame of content (title, domain, records
  with bound fields and state classes), applied through the
  `acacia-ui-mount` presentation calls.

## Flow

1. `graph_view_ui_system` collects this frame's hover, click and scroll
   UI actions from `EngineEventQueue` and resolves each to a graph element
   or the surface through the recorded identities.
2. For each `GraphViewer` with a loaded asset it calls
   `GraphViewState::retain_for_asset`, applies the interactions (hover,
   replace-select, zoom and horizontal pan) when the surface is
   interactive, then projects the asset and state.
3. Each projection is applied to the entity's mounted document in
   `UiDocumentStore`, and the element identities are stored back on
   `GraphViewUi` for the next frame's input.

## Invariants and decisions

1. Input changes only transient view state; topology comes from the
   immutable asset alone.
2. Records are keyed by element id, so surviving elements keep their
   mounted identity across frames and a stale input cannot select a
   recycled record.
3. The scene component stores only the asset id and `Interactive`; pan,
   zoom, selection, hover and telemetry are never serialized.
4. The plugin registers once (a schedule marker) and runs in `Update`,
   before the UI plugin's `LateUpdate` mount and layout pass.

## Dependencies

- `acacia-graph-view`, `acacia-ui-api`, `acacia-ui-core`, `acacia-ui-mount`,
  `acacia-ui-style`, `acacia-events`, `acacia-node`, `acacia-binary`,
  `acacia-api-desc`, `acacia-loader`, `acacia-ecs`, `acacia-app`,
  `acacia-core`; `acacia-ui-compiler` to build.
- Never `acacia-graph`, `acacia-graph-view-build`, `acacia-editor`,
  `acacia-import` or the scripting crates (held by
  `ui_projection_manifest_excludes_authoring_encoder_and_scripting_crates`).
- Dependents: `acacia-runtime` and `acacia` through their `acacia-graph`
  features, `acacia-build`.

## Features

- `authoring`: turns on the authoring features of `acacia-api-desc`,
  `acacia-binary` and `acacia-node` and gives the scene descriptor its
  serialize and default functions. `acacia-runtime` turns it on with
  `editor-host`.

## Testing

- `src/tests/lib`: projection content and record ids, a bundle mounted in
  a UI world where a click changes only selection, stale input against a
  recycled record, the scene descriptor round trip, and borderless node
  styles from the stylesheet.
- `tests/integration/main.rs`: the manifest boundary and a `cargo tree`
  check that `acacia-runtime` with `acacia-graph` reaches this crate but
  not graph authoring or the encoder.
- Steps: `breadth.acacia-graph-view-ui`.

## Entry points

- `GraphViewUiPlugin`, added by `acacia-runtime` in
  `crates/acacia-runtime/src/plugins/tail.rs`.
- `register_graph_view_descriptor`, also called by `acacia-build`
  (`crates/acacia-build/src/build/authoring_registry.rs`).
