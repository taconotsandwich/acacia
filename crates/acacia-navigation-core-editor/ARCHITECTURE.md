# acacia-navigation-core-editor

The editor parts the 2D and 3D navigation packages share: the
`Authoring.Navigation.Bake` route, its host handlers, the play-child
baker behind it, and the navigation debug overlay in the World View.

Package: `acacia-navigation2d`, `acacia-navigation3d`. Zone: tooling.

## Responsibilities

- Describes the `Acacia.Editor.Authoring.Navigation.Bake` job route and
  answers it in a bare session and in a running editor.
- Bakes the request's triangles into a navmesh in the play child, through
  `NavMeshBuilder3D` from `acacia-navigation3d`.
- Draws `NavDebugDrawBuffer`, which the 2D and 3D navigation debug systems
  fill, as gizmos in the World View.
- Holds no navigation logic and no game code; every part is behind a
  feature, so each host links only what it serves.

## Layout

| Module | Responsibility |
|---|---|
| `routes` | `NavigationRoute` and `ROUTES` (`route_group!`), added as a package route group of order 15 |
| `host` | The `PackageRouteHandler` and `PackageLiveRouteHandler` for package `acacia-navigation-core` |
| `bake` | The `NavMeshBaker` the play child runs: validates the geometry, maps `NavBakeParams` onto `AgentType` and `NavMeshBakeSettings3D`, returns a `NavBakeReport` |
| `world_view` | `NavigationEditorOverlayPlugin` and the `WorldViewAppStage` that adds it |

## Key types

- `NavigationRoute`: the route group's one operation, `Bake`, which
  both handlers match through `NavigationRoute::from_operation`.

## Flow

1. A bare session's `dispatch` bakes through `EditorSession::bake_navmesh`
   before it answers, with a finished job value.
2. A running editor's `dispatch_live` starts the bake as a job through
   `LiveRouteServices::start_navmesh_bake` and answers at once with the
   job's id, so a large bake holds up nothing else.
3. Either way the play child's runtime backend calls the first
   `NavMeshBaker` in the editor registry, the one this crate registers
   under `runtime`; a build without one refuses the bake.

## Invariants and decisions

1. The handlers refuse a request without `vertices` or `indices` before
   starting a job. The baker refuses malformed geometry (empty input,
   lengths not multiples of 3, an index past the last vertex) with its
   reason before building anything.
2. The route requires a runtime backend and either navigation package
   (`RouteRequirement::AnyEnginePackage`).
3. The overlay runs in `PreRender` after `NavDebugDraw` and before
   `COLLECT_GIZMOS_SET`, and its World View stage (order 52) follows the
   2D and 3D navigation stages (orders 50 and 51), so it draws the buffer
   they filled this frame. A schedule marker keeps it to one plugin per
   app.
4. Lines in the navigation debug systems' semantic colors (`COLOR_EDGE`,
   `COLOR_AGENT_PATH`, `COLOR_AGENT_VELOCITY`, `COLOR_OBSTACLE_CARVE`)
   draw in the viewport palette's colors at their own opacity; every
   other color, such as an area's, encodes data and is drawn as sent.

## Dependencies

- `acacia-editor-protocol`; `acacia-editor` (`host`, `world-view`, for
  the theme's `ViewportPalette`);
  `acacia-editor-play`, `acacia-editor-runtime`, `acacia-navigation3d`
  (`runtime`); `acacia-editor-host`, `acacia-gizmos`, `acacia-app`,
  `acacia-ecs`, `acacia-core` (`world-view`); `acacia-navigation` with
  `authoring` (`runtime`, `world-view`).
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-play-child`, `acacia-acceptance`.

## Features

- `routes`: the route spec, for the registry. Turned on by the
  `acacia-navigation2d` and `acacia-navigation3d` features of
  `acacia-acceptance`.
- `host`: `routes` plus the handlers; turned on by the navigation package
  features of `acacia-editor-cli` and `acacia-editor-app`.
- `runtime`: the play-child baker; turned on by
  `editor-package-acacia-navigation3d` in `acacia-play-child`.
- `world-view`: the debug overlay; turned on by `acacia-editor-app` and
  by `world-view-navigation3d-tests` in `acacia-acceptance`.

## Testing

- `src/tests/`: `routes`, `host` (a fake `LiveRouteServices`), `bake`
  and `world_view` (primitives into `Gizmos3D`).
- Steps: `breadth.acacia-navigation-core-editor` with `runtime`, `host`
  and `world-view`. `gpu.host-viewport-model` runs the acceptance World
  View tests with `world-view-navigation3d-tests`, which links the
  overlay.

## Entry points

- `register`, called from the package editor lists of
  `acacia-editor-app`, `acacia-editor-cli`, `acacia-play-child` and
  `acacia-acceptance`.
