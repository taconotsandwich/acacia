# acacia-navigation-core-editor

The editor parts of the shared navigation package: the
`Session.Navigation.Bake` route, its host handlers, and the navigation
debug overlay in the World View.

Package: `acacia-navigation`. Zone: tooling.

## Responsibilities

- Describes the `Acacia.Editor.Session.Navigation.Bake` job route and
  answers it in a bare session and in a running editor.
- Draws `NavDebugDrawBuffer`, which the 2D and 3D navigation debug systems
  fill, as gizmos in the World View.
- Holds no dimension-specific navigation logic, no baker and no game code;
  every part is behind a feature, so each host links only what it serves.

## Layout

| Module | Responsibility |
|---|---|
| `routes` | `NavigationRoute` and `ROUTES` (`route_group!`), added as a package route group of order 15 |
| `host` | The `PackageRouteHandler` and `PackageLiveRouteHandler` for package `acacia-navigation-core` |
| `world_view` | `NavigationEditorOverlayPlugin` and the `WorldViewAppStage` that adds it |

## Key types

- `NavigationRoute`: the route group's one operation, `Bake`, which
  both handlers match through `NavigationRoute::from_operation`.

## Flow

1. A bare session's `dispatch` bakes through `EditorSession::bake_nav_mesh`
   before it answers, with the bake's report.
2. A running editor's `dispatch_live` starts the bake as a job through
   `LiveRouteServices::start_nav_mesh_bake` and tells the host which session
   job it is, so a large bake holds up nothing else. The host has a `run`
   end with the bake's report and gives any other caller the run job's id.
3. Either way the play child's runtime backend calls the first
   `NavMeshBaker` in the editor registry (registered by
   `acacia-navigation3d-editor` under `runtime`); a build without one
   refuses the bake.

## Invariants and decisions

1. The handlers refuse a request without `vertices` or `indices` before
   starting a job.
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

- `acacia-editor-protocol`; `acacia-editor` (`host`); `acacia-editor-host`,
  `acacia-editor-theme`, `acacia-gizmos` with `authoring`, `acacia-app`,
  `acacia-ecs`, `acacia-core`, `acacia-navigation` with `authoring`, and
  `glam` (`world-view`).
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-editor-integration`, `acacia-world-view-integration`.

## Features

- `routes`: the route spec, for the registry.
- `host`: `routes` plus the handlers; turned on by
  `editor-package-acacia-navigation` in `acacia-editor-cli` and
  `acacia-editor-app`.
- `world-view`: the debug overlay; turned on by
  `editor-package-acacia-navigation` in `acacia-editor-app`.

## Testing

- `src/tests/`: `routes`, `host` (a fake `LiveRouteServices`), and
  `world_view` (primitives into `Gizmos3D`).
- Steps: `breadth.acacia-navigation-core-editor` with `host` and
  `world-view`. `gpu.world-view` runs `acacia-world-view-integration`'s
  navigation overlay tests.

## Entry points

- `register`, called from the package editor lists of
  `acacia-editor-app` and `acacia-editor-cli`.
