# acacia-terrain2d-editor

The editor side of the 2D spline terrain: the `Terrain2D`, `Spline2D` and
shape tool routes with their host handlers, a Rust facade over the managed
shape tool, and what the terrain package adds to the World View.

Package: `acacia-terrain2d`. Zone: tooling.

## Responsibilities

- Declares the `acacia-terrain2d` package routes and answers them in the
  editor host.
- Provides `Terrain2DShapeTool` for linked package editors and ships the
  point overlay page.
- Adds the 2D terrain plugins, shape profile preloading and terrain
  picking to the World View.
- Answers the managed `Spline2D`'s and `Terrain2D`'s static queries for
  editor hosts that cannot reach the runtime's exports, so the shape tool
  outlines, hit-tests and splits its spline there.
- Holds no shape math or gestures: outlines and split styles are
  `acacia-terrain2d`'s `Terrain2D`, splines are `acacia-spline`'s `Spline2D`,
  and the shape tool is the managed editor's, in
  `dotnet/Acacia/Editor/Terrain2D`.

## Layout

| Module | Responsibility |
|---|---|
| `routes` | `Terrain2DRoute`: two `Terrain2D` queries, five `Spline2D` queries and three shape tool routes |
| `host`, `terrain`, `spline` | The session and live package route handlers; the terrain and spline answers |
| `shape_tool` | `Terrain2DShapeTool`, `Terrain2DShapeToolError` |
| `src/world_view/` | `stages` (the plugins), `assets` (`ShapeProfile` loading), `picking` and `geometry` (the 2D hit test) |
| `build.rs` | Compiles the package's editor assets from `dotnet/Acacia/Editor/Terrain2D`; `PointOverlay.html` ships through `package_asset!` |

## Key types

- `Terrain2DRoute`: the route group, registered at `order` 22 between the
  authoring group's head and the editor tool routes.
- `Terrain2DShapeTool`: a handle to the active shape tool in an editor
  callback; reads the selected points, edits one spline point and its
  style in one undo step, and subscribes to
  `Terrain2DPointSelectionChanged`.

## Invariants and decisions

1. `Terrain2D` and `Spline2D` queries are pure geometry over the request,
   so any session answers them. Each builds the runtime `Spline2D` from the
   request's points, refusing what it refuses, and answers what the
   matching `acacia_spline2d_*` or `acacia_terrain2d_*` export answers:
   styles must number the points and be valid, parameters finite, and
   `detail` is clamped to 1 through 64. `dotnet/Acacia/Editor/EditorApi.cs`
   installs the managed queries that send them here while an editor bridge
   is installed.
2. Shape tool routes need a live editor: they dispatch through
   `LiveRouteServices::forward_managed_route` to the managed tool's
   registered route handlers, and an accepted edit requests a viewport
   frame. A refused edit, an unavailable handler, or a bare session answers
   an error without redrawing. A selection change raises
   `terrain2dPointSelectionChanged` without asking the tool.
3. Picking places a Terrain2D as the 2D pass draws it (at the origin with
   no transform), hit-tests its fill and edge triangles, and orders hits by
   the pass's sort key. A degenerate transform is a miss.
4. The World View gets a 2D surface while the world holds any Terrain2D,
   active or not.
5. `plugin` runs in the editor's script runtime; the headless editor CLI
   links only `host`, so it never reaches that runtime.

## Dependencies

- `acacia-editor-protocol` always; `acacia-spline` (`plugin`, `host`);
  `acacia-editor-rs`, `acacia-script-rs`, `thiserror` (`plugin`);
  `acacia-editor`, `acacia-core` (`host`); `acacia-editor-host`,
  `acacia-ecs`, `acacia-render`, `acacia-core` (`world-view`); `acacia-terrain2d` (plus
  `render-2d` for `world-view`); `acacia-editor-build` to build.
- Dependents: `acacia-editor-app` (`host`, `world-view`),
  `acacia-editor-cli` and `acacia-editor-cdylib` (`host`).

## Features

- `plugin` (default): `Terrain2DShapeTool` and the point overlay.
- `routes`: the route specs alone. `host`: `routes` and their handlers.
- `world-view`: the World View stage, assets and picking.

## Testing

- `src/tests/host.rs`, `src/tests/terrain.rs`, `src/tests/spline.rs`,
  `src/tests/shape_tool.rs`: invariants 1 and 2 and the facade against a
  fake host. `dotnet/Acacia/Editor/Tests/EditorApiSurfaceTests.Spline2D.cs`
  and `EditorApiSurfaceTests.Terrain2D.cs` drive the queries from C#
  through the native editor host.
- `crates/acacia-editor-integration/tests/integration/` holds
  `terrain_shape_tool` and `terrain_point_overlay`;
  `crates/acacia-world-view-integration/tests/integration/` holds
  `world_view_rendering_terrain2d`.
- Steps: `breadth.acacia-terrain2d-editor` (`host`, `world-view`),
  `coreclr.editor-terrain-extensions`, `gpu.world-view`,
  `replay.route-inventory-snapshot`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`,
  `crates/acacia-editor-cli/src/package_editors.rs` and
  `crates/acacia-editor-cdylib/src/lib.rs`.
- `Terrain2DShapeTool::active` for linked package editors.
