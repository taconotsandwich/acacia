# acacia-graph-editor

The editor side of the `acacia-graph` package: the authoring session of an
open graph and its routes, the graph domains' schemas the editor builds
palettes and asset templates from, the Animation and Behavior Inspector
windows, and with `shell` the Graph panel.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Opens an authored `type = "Graph"` source into an editor session and
  commits each gesture as one graph transaction on its source bytes.
- Projects the open graph into the rows, geometry and hit rects the Graph
  panel draws, and serves the `Acacia.Editor.Authoring.Graph.*` routes.
- Declares the schemas of the shader, animation and behavior domains, so
  the editor knows no domain itself.
- Holds no compiler: compiling and baking are `acacia-graph-import` and
  the domain crates' compilers.

## Layout

| Module | Responsibility |
|---|---|
| `geometry` | `GraphViewport`, `GraphNodeBoxMetrics`: pan/zoom clamping and node port anchor layout (crate-private) |
| `graph_authoring` | `GraphEditorSnapshot`, `GraphViewState`, `GraphImportState`, `GraphEditOutcome`, palette and template options, `GraphAuthoringError`; the open graph's source, view, diagnostics and import feedback |
| `session` | `GraphEditing` and `GraphSession` on `EditorSession`: open, reload, close, `apply_graph_commands`, nodes, edges, regions, lists, references, clipboard; `session::schemas` holds the declared domains and `GraphSchemaHookError` |
| `project` | `open_graph_asset_source`, `create_graph_asset`, `commit_graph_edit_journaled` |
| `graph_projection` | `GraphProjector`: nodes, ports, wires, groups, notes, hit rects and `GraphPropertyProjection` rows |
| `graph_surface`, `frame`, `snapshot` | `GraphSurfaceState`, gestures, menus, `GraphPanel` and `GraphProjectionError`; `GraphFrame` through `GraphSessionHandle`; `GraphPanelSnapshot` |
| `routes`, `host` | `ROUTES` (`GraphRoute`), in a shader group and a package group; the `acacia-graph` package route handler |
| `extension_hooks` | Installs the schemas running Rust editors declare, with hooks for connections and validation |
| `shader`, `animation`, `behavior` | `ShaderGraphSchema`, `AnimationGraph`, `BehaviorGraph`: `graph_schema` providers for `acacia.shader`, `acacia.animation3d` and `acacia.behavior` |
| `animation_inspector`, `behavior_inspector`, `inspector_lines` | The inspector windows, models and errors (`AnimationInspectorError`, `BehaviorInspectorError`, `InspectorRouteError`); documents in `editor-assets/`, compiled by `build.rs` |
| `shell` (private) | `GRAPH_PANEL` in `SHELL_PANELS`, `GRAPH_ASSETS` in `ASSET_CREATE_ITEMS` |

## Key types

- `GraphEditing`: the session's graph authoring surface, used by other
  package editors and the routes.
- `GraphEditorSnapshot`: a clone of the open graph for projection, so a
  render cannot reach authoring state behind the transaction boundary.
- `GraphImportState`: whether the last commit imported or failed.
- `AnimationInspection`, `BehaviorInspection`: the inspector models.

## Flow

1. On extension load, `install_graph_schemas` reads the schema of each
   domain a running Rust editor declares and installs it with hooks.
2. Opening a graph parses its source into the session and validates it
   with the core rules and the domain's diagnostics.
3. A gesture previews locally; on release `apply_graph_commands` runs the
   batch as one `GraphTransaction`, and `commit_graph_edit_journaled`
   rewrites the source as one exact-byte history entry and reimports it.
4. The session domain projects a `GraphPanelSnapshot` (graph, palette,
   templates) for the panel and the asset create items.

## Invariants and decisions

1. The graph model stays in the editor: only domain compiler output is a
   runtime asset, and no route takes a raw document or source bytes.
2. A commit refuses a source that changed on disk since it was read
   (`ExternalSourceChange`); a failed import keeps the edit and reports
   `GraphImportState::Failed`.
3. Projection is pure: ids and surface coordinates are derived from the
   document on every call and never written back. Viewport, selection and
   framing are transient view state.
4. A domain no editor declares keeps the generic rules: the palette offers
   the kinds the document holds and ports connect by type.
5. The schemas run in the editor's Rust script runtime (`schemas`). The
   headless editor CLI links `host` alone and does not reach that runtime.
6. The behavior schema rereads the project's task catalog on every call.
7. The inspector models read only through editor routes, so a panel, a
   piped session and a test get the same answers; a row read at an older
   revision moves nothing.

## Dependencies

- Always `acacia-graph`, `acacia-editor-protocol`, `linkme`;
  `acacia-editor-build` to build.
- `schemas`: `acacia-editor-rs`, `acacia-script-rs`, `acacia-shader`.
  `host`: `acacia-editor`, `acacia-editor-host`, `acacia-import`,
  `acacia-asset`, `acacia-api-desc`.
- `behavior`: `acacia-behavior` (`graph-authoring`, `inspection`),
  `acacia-binary`, `acacia-paths`. `animation3d`: `acacia-animation3d`
  (`graph-authoring`), `acacia-value`. `shell`: `acacia-editor-ui`, the
  `acacia-ui-*` crates, `acacia-window`.
- Dev: `acacia-paths`, for the shared editor driver the integration tests
  include, which finds the editor UI under the engine source root.
- Dependents: `acacia-editor-app` (`host`, `shell`), `acacia-editor-cli`
  (`host`, no default features), `acacia-animation3d-editor`,
  `acacia-audio-media-editor` and `acacia-audio-workspace-editor`.

## Features

- `schemas` (default): the shader schema and the script runtime crates.
- `routes`: the route declarations. `host`: the session, projection,
  route handler and extension hooks; implies `routes`.
- `behavior`, `animation3d`: that domain's schema and inspector window,
  turned on with the package in the editor app.
- `shell`: the Graph panel and the graph items of the asset create menu.

## Testing

- `src/tests/`: projection (hit testing, wires, minimap and snap,
  properties), surface gestures and menus, the session (clipboard,
  connections, hierarchy, previews, properties, schemas, an empty
  domain), the shader and animation schemas and the inspector models.
- `tests/integration/main.rs` (needs `host`): route dispatch and the
  schema lifecycle across extension reloads; with `shell`, the mounted
  panel's drags, sliders, fields, menus, navigation and zoom.
- Steps: `breadth.acacia-graph-editor` (features `host`, `shell`);
  `fast.graph-editor-tests` (the integration tests, with `host`, `shell`);
  `animation.transactions.graph`,
  `animation.preview.graph-replacement.document` and
  `animation.preview.close.graph`;
  `animation.inspection.stale.panel-source`,
  `animation.inspection.stale.panel-selection` and the
  `animation.inspection.panel.*` steps (feature `animation3d`);
  `behavior.identity.inspection-revision` (feature `behavior`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
- `GraphEditing`, used by `acacia-animation3d-editor` and
  `acacia-audio-workspace-editor`.
- `open_animation_inspector` and `open_behavior_inspector`, the Window
  menu items of the inspector windows.
