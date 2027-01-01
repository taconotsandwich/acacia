# acacia-navigation

The navigation pieces both dimensions share: agent types, areas and their
costs, project settings, polygon geometry, corridor search and funnel
smoothing, ORCA local avoidance, debug-draw primitives, and the runtime
installer and set names the 2D and 3D runtimes order against.

Package: `acacia-navigation`. Zone: runtime.

## Responsibilities

- Owns the dimension-free algorithms: `find_corridor` (A* over a polygon
  graph), `funnel_walk` (string pulling over planar portals), the
  fixed-point polygon booleans in `geometry`, and `RvoSimulation`.
- Owns the shared resources: `NavigationSettings` (the `[navigation]` table
  of `<name>.acaprj`), `NavAreaCosts`, `NavDebugConfig` and
  `NavDebugDrawBuffer`, installed once by `install_navigation_runtime`.
- Holds no navmesh, component, plugin or C ABI. `acacia-navigation2d` and
  `acacia-navigation3d` own their navmeshes, components and systems;
  `acacia-navigation-ffi` exports the shared parts to scripts.

## Layout

| Module | Responsibility |
|---|---|
| `agent`, `path` | `NavAgentState<V>` and the steering helpers both agent systems call (`sync_rvo_agent`, `advance_agent_waypoints`, `steer_agent_velocity`, `auto_braking_speed`, `navigation_delta_secs`); `NavPoint` over `Vector2` and `Vector3`; `NavPath` |
| `component`, `raycast` | `NavAgentError`, `NavObstacleError` and the checks the components of both dimensions share; `NavRaycastReason` |
| `agent_type`, `area`, `area_costs`, `settings` | `AgentType` and `NavAgentTypeId`; `NavAreaId`, `NavMeshArea` with the built-in areas 0-2 and `MAX_AREAS`; `NavAreaCosts` per agent type; `NavigationSettings` and `NavigationAvoidanceDefaults` as a settings provider |
| `corridor`, `funnel` | `find_corridor` and `Corridor`; `funnel_walk`, `FunnelCorner`, `signed_area_2d` |
| `geometry` | `PolygonWithHoles` and `union`, `subtract`, `intersect`, `erode`, `stroke_polyline`, `convex_partition`, `rounded_box_footprint`, `circle_footprint` over `i_overlay` and `i_triangle` |
| `rvo` | `RvoSimulation` and `RvoAgentParams`; `orca` builds half-planes, `linear_program` solves them, `kdtree` finds neighbours through `kiddo`; `RvoAgentRegistry` |
| `debug` | `NavDebugFlags`, `NavDebugConfig`, `NavDebugDrawBuffer` and its primitives (`DebugTri`, `DebugLine`, `DebugPoint`, `DebugArc`), `NavDebugPlane`, and draw helpers such as `push_agent_debug` |
| `runtime` | The set names (`NAV_CONFIG_INIT_SET`, `NAV_OBSTACLE_CARVE_SET`, `NAV_AGENT_UPDATE_SET`, `NAV_RVO_STEP_SET`, `NAV_DEBUG_DRAW_SET`), `install_navigation_runtime`, `NavigationPluginError` |
| `src/engine.rs` | Engine-internal helpers and validated mutation primitives for `NavAreaCosts` and `NavDebugConfig`, and the `NavPath` constructors |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `NavPoint`: the vector operations steering and paths need, implemented
  for `Vector2` and `Vector3`; `to_rvo_vec2` projects a 3D point onto XZ, so
  avoidance always runs in a plane.
- `NavAgentState<V>`: an agent's runtime state (destination, path,
  waypoint index, velocities, arrival, pending relative move).
  `NavMeshAgent2D` and `NavMeshAgent3D` embed it.
- `NavAgentTypeId` and `NavAreaId`: the ids of an agent type and an area
  that navmeshes, queries, components and the cost table are keyed by.
  Serde writes each as its bare integer, so settings and navmesh files
  keep their format. `NavAreaId::new` refuses an area from `MAX_AREAS` up;
  a stored one reads as not walkable.
- `NavAreaCosts`: area costs per agent type over shared defaults, with a
  `generation` counter that moves on every change.
- `RvoSimulation`: agents and static obstacle segments; `step` picks each
  agent's velocity and leaves positions to the caller.

## Flow

1. `install_navigation_runtime` registers `NavigationSettings` as settings,
   inserts `NavAreaCosts`, `NavDebugConfig` and `NavDebugDrawBuffer`, adds
   `apply_config_area_costs_system` to `EarlyUpdate` under
   `NAV_CONFIG_INIT_SET`, and orders `FixedUpdate` as obstacle carve,
   agent update, RVO step.
2. In a dimension crate's agent system, each agent pushes its position
   through `sync_rvo_agent`, advances waypoints and steers its preferred
   velocity; `RvoAgentRegistry::release_undriven` removes agents not driven
   this tick.
3. `RvoSimulation::step` snapshots every agent, builds a kd-tree over the
   positions, builds ORCA half-planes per neighbour and obstacle, and
   solves the 2D linear program, falling back to the 3D program when it is
   infeasible. The dimension crate integrates the result.
4. In `PreRender`, `clear_nav_debug_draw` empties the buffer first in
   `NAV_DEBUG_DRAW_SET`; the dimension debug systems then fill it.

## Invariants and decisions

1. The search never sees geometry: `find_corridor` reads the graph only
   through its neighbour and heuristic closures, so `acacia-navigation2d`
   and `acacia-navigation3d` share one A*.
2. Polygon booleans run on a fixed-point integer grid, so the same input
   gives the same polygons on every platform and bakes reproduce.
3. `RvoSimulation::step` is deterministic: velocities come from one
   snapshot, and an agent stuck for `STUCK_THRESHOLD` ticks gets a
   deterministic perturbation of its LP input only. It is a mitigation;
   ORCA does not guarantee progress for every crowd. An agent whose own
   state, neighbours and obstacles are bit for bit those of its last
   solve keeps that velocity, so a standing agent builds no half-plane.
4. `install_navigation_runtime` runs once per app through a schedule
   marker. Both dimension plugins call it, so an app with both shares one
   settings resource, cost table and debug buffer.
5. `NavAreaCosts::set` refuses a negative or non-finite cost with
   `AreaCostError`, and cost 0 blocks the area. Each dimension's navigation world copies the table when its
   `generation` differs from the shared one.
6. The clear system is added to `NAV_DEBUG_DRAW_SET` before any producer;
   systems in one set run in insertion order.
7. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app` (settings, schedule, `Time`),
  `acacia-binary` (settings tables); `i_overlay`, `i_triangle` and
  `kiddo` for geometry and neighbour search.
- Dependents: `acacia-navigation2d`, `acacia-navigation3d`,
  `acacia-navigation-ffi`, `acacia-navigation2d-ffi`,
  `acacia-navigation3d-ffi`, `acacia-navigation-core-editor`,
  `acacia-navigation3d-editor`, `acacia-rendering-editor`,
  `acacia-tilemap`, `acacia-tilemap3d`, `acacia`, `acacia-build` and `acacia-editor-manifest`.

## Features

- `authoring`: forwards `authoring` to `acacia-app` and `acacia-binary`,
  derives `Serialize` for the settings and implements
  `AuthoringSettingsProvider` for `NavigationSettings`, so the editor can
  write the `[navigation]` table. Turned on by the `authoring` features of
  `acacia-navigation2d` and `acacia-navigation3d`, by
  `acacia-editor-manifest`, `acacia-navigation-core-editor`,
  `acacia-navigation3d-editor` and `acacia-rendering-editor`.

## Testing

- `src/tests/` mirrors the modules, `src/tests/rvo/` per avoidance part.
- Steps: `breadth.acacia-navigation`.

## Entry points

- `install_navigation_runtime`, called from the plugins of
  `acacia-navigation2d` and `acacia-navigation3d`.
- `script`: opt-in script surface re-exporting the ids, `NavAreaCosts`, `NavRaycastReason` and the error types.
