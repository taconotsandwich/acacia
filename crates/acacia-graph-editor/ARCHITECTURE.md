# acacia-graph-editor

The editor side of the `acacia-graph` package: multi-session authoring of
open graphs and their routes, live overlay and node-preview registries, the
shared inspector-line window helper, and with `shell` the Graph panel.

Package: `acacia-graph`. Zone: tooling.

## Responsibilities

- Opens authored `type = "Graph"` sources into concurrent `GraphSessionId`
  editor sessions and commits each gesture as one graph transaction on its
  source bytes.
- Projects the active graph into the rows, geometry and hit rects the Graph
  panel draws, and serves the `Acacia.Editor.Session.Graph.*` routes.
- Holds no domain schema, preview renderer or inspector window: each domain
  registers its schema, live adapter, preview provider and companion windows
  in its own editor crate.
- Holds no compiler: compiling and baking are `acacia-graph-import` and the
  domain crates' compilers.

## Layout

| Module | Responsibility |
|---|---|
| `live` | Engine-internal `GraphLiveAdapter` (`&InspectionSnapshot`), `DynamicGraphLiveAdapter`, `GraphLiveAdapterRegistry`, `GRAPH_LIVE_ADAPTERS` (shared live overlay value types live in `acacia-graph`) |
| `preview` | `GraphNodePreviewRegistry` (shared preview request/answer/provider types live in `acacia-graph`) |
| `geometry` | `GraphViewport`, `GraphNodeBoxMetrics`: pan/zoom clamping and node port anchor layout (crate-private) |
| `graph_authoring` | `GraphEditorSnapshot`, `GraphSessionSummary`, `GraphContextActionExecution`, `GraphViewState`, `GraphImportState`, `GraphEditOutcome`, palette and template options, `GraphAuthoringError` |
| `session` | `GraphEditing` and `GraphSession` on `EditorSession`: concurrent `GraphSessionId` sessions, reload, close, `apply_graph_commands`, nodes, edges, regions, lists, references, variables, clipboard, context actions, search entries, node previews, live inspection capture and per-session debug targets; `session::schemas` holds declared domains, hooks and providers |
| `project` | `open_graph_asset_source`, `create_graph_asset`, `commit_graph_edit_journaled`; `create_shader_graph_material_asset`, an instance of the material shader a Shader Graph publishes at `#graph/material.acaciadata` |
| `graph_projection` | `GraphProjector`: nodes, ports, wires, groups, notes, hit rects, `GraphPropertyProjection` rows, `apply_live_state` live overlay attachment, and `apply_node_preview_errors` failed-preview attachment |
| `graph_surface`, `frame`, `snapshot` | `GraphSurfaceState`, gestures, menus, `GraphPanel` and `GraphProjectionError`; `GraphFrame` through `GraphSessionHandle` (evaluating panel previews outside the session borrow only on initial show, revision change, or provider replacement, deferred while dragging); `GraphPanelSnapshot` |
| `routes`, `host` | `ROUTES` (`GraphRoute`); the `acacia-graph` package route handler (`host::encoding` for wire encoding and arg parsing) and live route handler releasing the session borrow across `NodePreviews` provider calls |
| `extension_hooks` | Installs graph schemas, live adapters, and node preview providers declared by running editor extensions after validating each schema with `acacia-graph`, reporting unreadable project packages once without compiler refusals, and refusing domains without a compiler from `acacia_import::compiled_graph_domains`, with hooks for connections, validation, property choices, subgraphs, context actions, search entries, live snapshot mapping, and inline previews |
| `inspector_lines` | Shared inspector window helper (`InspectorWindowCore`, `InspectorModel`, `InspectorLine`, `InspectorRouteError`, `InspectorRoutes`) and `editor-assets/inspector.css` |
| `shell` (private) | `GRAPH_PANEL` in `SHELL_PANELS`, `GRAPH_ASSETS` in `ASSET_CREATE_ITEMS`; `shell::live` drives the toolbar debug-target picker and per-frame live overlay capture |

## Key types

- `GraphSessionId` (from `acacia-graph`): UUID handle addressing one open
  graph session across concurrent tabs or embedded custom tool windows
  (`EmbedInWindow`).
- `GraphEditing`: the session's graph authoring surface, used by other
  package editors and the routes.
- `GraphEditorSnapshot`: a clone of one open graph for projection, so a
  render cannot reach authoring state behind the transaction boundary.
- `GraphImportState`: whether the last commit imported or failed.
- `GraphLiveState`, `GraphLiveAdapter`, `DynamicGraphLiveAdapter` and
  `GraphLiveAdapterRegistry`: live runtime overlay and static/dynamic
  adapter resolution.
- `GraphNodePreviewProvider` and `GraphNodePreviewRegistry`: dynamic inline
  node preview resolution cleared on project reset; `GraphDomain` stores the
  latest failure text per `(GraphSessionId, NodeId)` so both route and panel
  evaluations update it, logs full detail once per failure transition to the
  Console, and renders panel failures directly from that map.

## Flow

1. On extension load, `install_graph_extensions` reads the graph schemas,
   live adapters, and node preview providers declared by running extensions,
   validates every schema with `acacia-graph`, refuses domains without a
   registered compiler, and installs the accepted entries into `GraphDomain`.
   `replace_graph_schemas` and `register_graph_schema_provider` also enforce
   `GraphSchema::validate`.
2. Opening a graph parses its source into a `GraphSessionId` entry in
   `GraphDomain` and validates it with core rules and domain diagnostics.
3. A gesture previews locally; on release `apply_graph_commands` runs the
   batch as one `GraphTransaction`, and `commit_graph_edit_journaled`
   rewrites the source as one exact-byte history entry and reimports it.
4. Routes accept an optional `session` UUID to address any open session or
   default to the active session; `GraphPanelSnapshot` projects the active
   session for the panel and asset create items.

## Invariants and decisions

1. The graph model stays in the editor: only domain compiler output is a
   runtime asset, and no route takes a raw document or source bytes.
2. A commit refuses a source that changed on disk since it was read
   (`ExternalSourceChange`); a failed import keeps the edit and reports
   `GraphImportState::Failed`.
3. Per-session state (`GraphEditorSession`, debug target pin and last live
   inspection session) is keyed by `GraphSessionId` so concurrent sessions
   never overwrite each other; the clipboard is shared across sessions.
4. Dynamic `GraphLiveAdapterRegistry` and `GraphNodePreviewRegistry` live on
   `GraphDomain` and clear on `reset_project`; live lookup checks dynamic
   adapters before falling back to static `GRAPH_LIVE_ADAPTERS`.
5. Projection is pure: ids and surface coordinates are derived from the
   document on every call and never written back. Viewport, selection and
   framing are transient view state.
6. Domain schemas, live adapters, and preview providers run in either the
   editor's Rust script runtime or its managed CoreCLR session. The headless
   editor CLI links `host` alone and does not reach those runtimes.
7. Domain inspector models read only through editor routes, so a panel, a
   piped session and a test get the same answers.

## Dependencies

- Always `acacia-graph`, `acacia-core`, `acacia-inspection`,
  `acacia-editor-protocol`, `linkme`, `serde`, `uuid`.
- `host`: `acacia-editor`, `acacia-editor-host`, `acacia-import`,
  `acacia-asset`, `acacia-api-desc`, `acacia-shader`, `serde_json`,
  `thiserror`, `toml`.
- `inspector`: `acacia-editor-rs`, `serde_json`, `thiserror`.
  `shell`: `acacia-editor-ui`, the `acacia-ui-*` crates, `acacia-window`.
- Dev: `acacia-node` and `acacia-paths`, for Play live-state route tests and
  the shared editor driver the integration tests include.
- Dependents: `acacia-editor-app` (`host`, `shell`), `acacia-editor-cli`
  (`host`, no default features), `acacia-animation3d-editor`,
  `acacia-behavior-editor`, `acacia-audio-media-editor` and
  `acacia-rendering-editor`.

## Features

- `routes`: the route declarations. `host`: the session, projection,
  route handler and extension hooks; implies `routes`.
- `inspector`: exposes `inspector_lines` for domain inspector windows.
- `animation2d`, `animation3d`, `audio`, `behavior`, `rendering3d`: optional
  `acacia-import?/acacia-*` passthroughs enabled by domain graph editors so
  any host linking `host` compiles those domains' graph compilers.
- `shell`: the Graph panel and the graph items of the asset create menu.

## Testing

- `src/tests/`: projection (hit testing, wires, minimap and snap,
  properties), surface gestures and menus, live and preview registries, and
  the session (clipboard, connections, hierarchy, multi-session, previews,
  properties, schemas and an empty domain).
- `tests/integration/main.rs` (needs `host`): route dispatch, multi-session,
  variable, action, search, preview and Play/remote live-state contracts;
  with `shell`, the mounted panel's drags, sliders, fields, menus,
  navigation, zoom, live overlay and debug-target picker.
- Steps: `breadth.acacia-graph-editor` (features `host`, `shell`);
  `fast.graph-editor-tests` (the integration tests, with `host`, `shell`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
- `GraphEditing`, used by `acacia-animation3d-editor` and the composed
  editor tests (`acacia-editor-app`, `acacia-editor-integration`).
