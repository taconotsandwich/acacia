# acacia-graph-editor

The editor side of the `acacia-graph` package: the authoring session of an
open graph and its routes, the shared inspector-line window helper, and
with `shell` the Graph panel.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Opens an authored `type = "Graph"` source into an editor session and
  commits each gesture as one graph transaction on its source bytes.
- Projects the open graph into the rows, geometry and hit rects the Graph
  panel draws, and serves the `Acacia.Editor.Authoring.Graph.*` routes.
- Holds no domain schema or inspector window: each domain declares its
  schema and companion windows in its own editor crate.
- Holds no compiler: compiling and baking are `acacia-graph-import` and
  the domain crates' compilers.

## Layout

| Module | Responsibility |
|---|---|
| `live` | `GraphLiveState`, `GraphNodeLiveState`, `GraphEdgeLiveState`, `GraphLiveStatus`, `GraphLiveAdapter`, `GRAPH_LIVE_ADAPTERS`: engine-internal live runtime state and domain adapter registry |
| `geometry` | `GraphViewport`, `GraphNodeBoxMetrics`: pan/zoom clamping and node port anchor layout (crate-private) |
| `graph_authoring` | `GraphEditorSnapshot`, `GraphViewState`, `GraphImportState`, `GraphEditOutcome`, palette and template options, `GraphAuthoringError`; the open graph's source, view, diagnostics and import feedback |
| `session` | `GraphEditing` and `GraphSession` on `EditorSession`: open, reload, close, `apply_graph_commands`, nodes, edges, regions, lists, references, clipboard, live inspection capture and debug target selection; `session::schemas` holds the declared domains and `GraphSchemaHookError` |
| `project` | `open_graph_asset_source`, `create_graph_asset`, `commit_graph_edit_journaled` |
| `graph_projection` | `GraphProjector`: nodes, ports, wires, groups, notes, hit rects, `GraphPropertyProjection` rows and `apply_live_state` live overlay attachment |
| `graph_surface`, `frame`, `snapshot` | `GraphSurfaceState`, gestures, menus, `GraphPanel` and `GraphProjectionError`; `GraphFrame` (with optional live state) through `GraphSessionHandle`; `GraphPanelSnapshot` |
| `routes`, `host` | `ROUTES` (`GraphRoute`), in a shader group and a package group; the `acacia-graph` package route handler |
| `extension_hooks` | Installs the schemas running Rust editors declare, with hooks for connections and validation |
| `inspector_lines` | Shared inspector window helper (`InspectorWindowCore`, `InspectorModel`, `InspectorLine`, `InspectorRouteError`, `InspectorRoutes`) and `editor-assets/inspector.css` used by domain editor crates |
| `shell` (private) | `GRAPH_PANEL` in `SHELL_PANELS`, `GRAPH_ASSETS` in `ASSET_CREATE_ITEMS`; `shell::live` drives the toolbar debug-target picker and per-frame live overlay capture while Play or remote inspection runs |

## Key types

- `GraphEditing`: the session's graph authoring surface, used by other
  package editors and the routes.
- `GraphEditorSnapshot`: a clone of the open graph for projection, so a
  render cannot reach authoring state behind the transaction boundary.
- `GraphImportState`: whether the last commit imported or failed.
- `GraphLiveState` and `GraphLiveAdapter`: live runtime state overlay and the
  `linkme` adapter contract (`GRAPH_LIVE_ADAPTERS`) domain editor crates
  implement.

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
5. Domain schemas run in the editor's Rust script runtime in their own
   editor crates. The headless editor CLI links `host` alone and does not
   reach that runtime.
6. Domain inspector models read only through editor routes, so a panel, a
   piped session and a test get the same answers.

## Dependencies

- Always `acacia-graph`, `acacia-core`, `acacia-inspection`,
  `acacia-editor-protocol`, `linkme`, `serde`, `uuid`.
- `host`: `acacia-editor`, `acacia-editor-host`, `acacia-import`,
  `acacia-asset`, `acacia-api-desc`, `acacia-shader`.
- `inspector`: `acacia-editor-rs`, `serde_json`.
  `shell`: `acacia-editor-ui`, the `acacia-ui-*` crates, `acacia-window`.
- Dev: `acacia-node` and `acacia-paths`, for Play live-state route tests and
  the shared editor driver the integration tests include.
- Dependents: `acacia-editor-app` (`host`, `shell`), `acacia-editor-cli`
  (`host`, no default features), `acacia-animation3d-editor`,
  `acacia-behavior-editor`, `acacia-audio-media-editor`,
  `acacia-audio-workspace-editor` and `acacia-rendering-editor`.

## Features

- `routes`: the route declarations. `host`: the session, projection,
  route handler and extension hooks; implies `routes`.
- `inspector`: exposes `inspector_lines` for domain inspector windows.
- `shell`: the Graph panel and the graph items of the asset create menu.

## Testing

- `src/tests/`: projection (hit testing, wires, minimap and snap,
  properties), surface gestures and menus, the session (clipboard,
  connections, hierarchy, previews, properties, schemas and an empty
  domain).
- `tests/integration/main.rs` (needs `host`): route dispatch and Play/remote
  live-state contracts; with `shell`, the mounted panel's drags, sliders,
  fields, menus, navigation, zoom, live overlay and debug-target picker.
- Steps: `breadth.acacia-graph-editor` (features `host`, `shell`);
  `fast.graph-editor-tests` (the integration tests, with `host`, `shell`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
- `GraphEditing`, used by `acacia-animation3d-editor` and
  `acacia-audio-workspace-editor`.
