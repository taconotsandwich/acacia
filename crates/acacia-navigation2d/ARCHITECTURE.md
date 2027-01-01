# acacia-navigation2d

2D navigation in the XY plane: navmesh baking from outlines and obstacles,
path queries, the surface, agent and obstacle components, and
`NavigationPlugin2D`, which schedules the 2D systems on the shared
navigation runtime.

Package: `acacia-navigation2d`. Zone: runtime.

## Responsibilities

- Owns `NavMesh2D` and `NavMeshQuery2D` (paths, sampling, raycasts,
  reachability), one per agent type, held by `NavigationWorld2D`.
- Owns the bake: `NavMeshBuilder2D` turns outlines, obstacle shapes and
  `NavMeshSource2D` components into convex polygons through the geometry of
  `acacia-navigation`.
- Owns the components `NavMeshSurface2D`, `NavMeshAgent2D`,
  `NavMeshObstacle2D` and `NavMeshSource2D`, their node descriptors, the
  `navigation2d` settings and the 2D systems.
- Uses the shared A*, funnel, avoidance and debug buffer of
  `acacia-navigation`. Holds no C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `bake`, `bake_mesh`, `collect` | `NavMeshBuilder2D`, `NavMeshBakeSettings2D`, `BakeError2D`; building a `NavMesh2D` from convex polygons; gathering a scene's surfaces, sources and obstacles |
| `nav_mesh`, `query` | `NavMesh2D`, `NavMeshPolygon2D` and `NavMeshStats2D`; `NavMeshQuery2D`, `NavMeshHit2D`, `NavRaycastHit2D` |
| `world` | `NavigationWorld2D` (navmeshes per agent type, carving, async paths through `PathHandle2D`) and `Avoidance2D` |
| `components`, `source`, `node_descriptors` | The four components and the three descriptor functions; a setter refuses what the C ABI refuses |
| `warp` | `NavMeshAgent2D::warp`: the nearest walkable point, the teleport of the node and the cleared path |
| `settings` | `NavigationSettings2D`: auto bake, obstacle layers, bake settings |
| `systems` | Auto bake, area-cost sync, obstacles, agents, the RVO step and integration, debug draw |
| `physics` | `collect_collider_obstacles`, compiled with `physics-2d` |
| `plugin` | `NavigationPlugin2D`, `register_navigation_2d_components`, `register_navigation_2d_node_descriptors` |
| `src/engine.rs` | Engine-internal APIs for `NavigationWorld2D`, `NavMeshBuilder2D` and the two halves of a warp the C ABI defers |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `NavigationWorld2D`: the loaded navmeshes keyed by agent type, each
  with its `NavMeshQuery2D`, the base meshes carving starts from, a load
  generation per agent type, and the area costs synced last, which every
  navmesh loaded later receives. Scripts query it directly: `find_path`,
  `find_path_async` through `PathHandle2D`, `sample_position`, `raycast`
  and `is_reachable`.
- `NavMeshQuery2D`: snaps both ends of a path onto the mesh, runs
  `find_corridor` over polygon neighbours, then `funnel_walk` over the
  shared edges.
- `Avoidance2D`: the 2D `RvoSimulation` and its `RvoAgentRegistry`.

## Flow

1. `NavigationPlugin2D::build` registers the components and descriptors,
   calls `install_navigation_runtime`, registers `NavigationSettings2D`, and
   inserts `NavigationWorld2D` and `Avoidance2D`.
2. In `EarlyUpdate`, `sync_area_costs_system_2d` copies the shared
   `NavAreaCosts` into every query when their generations differ.
3. In `FixedUpdate`, `auto_bake_system` runs before obstacle carving and
   rebakes every agent type when the collected scene, the agent types or
   the bake settings differ from the last bake.
   `nav_mesh_obstacle_system_2d` rebuilds the avoidance walls and recarves
   the navmeshes; `nav_mesh_agent_system_2d` plans paths and steers;
   `rvo_step_system_2d` steps avoidance and `rvo_system_2d` moves each
   agent's `Transform2D`.
4. In `PreRender`, `nav_debug_draw_nav_mesh_2d` and `nav_debug_draw_2d`
   fill `NavDebugDrawBuffer`.

## Invariants and decisions

1. A bake unions the walkable outlines, subtracts the union of the
   obstructions and not-walkable outlines, erodes by the agent radius,
   then partitions area by area from the highest index down, so the
   higher area wins where outlines overlap.
2. Loading, unloading or recarving a navmesh bumps its generation; an
   agent whose path comes from another generation drops it and finds a
   fresh one.
3. Carving subtracts each carving obstacle's footprint, grown by the agent
   radius, from the base mesh. An obstacle counts as changed when its
   shape, rotation or scale changes or it moves past its
   `carve_move_threshold`. The obstacle system builds footprints and
   carves an agent type only after a carving obstacle, its navmesh or its
   carve changed. A refused carve caches its footprints so
   unchanged inputs are not retried until footprints change or the navmesh
   is cleared, reloaded or unloaded.
4. Auto bake unloads only navmeshes it baked itself, so a navmesh loaded
   through `load_nav_mesh` survives a scene with no walkable area.
5. The plugin builds once per app through a schedule marker, and inserts
   a `NodeComponentRegistry` when the app has none.
6. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).
7. `raycast` answers `None` only when the whole way is walkable; a ray that
   starts off the mesh, or an agent type with no navmesh, is a
   `NavRaycastHit2D` at the start with its `NavRaycastReason`.
8. A warp moves the node through the `acacia-ecs` teleport, so the physics
   body follows and nothing is interpolated.
9. `find_path_async` searches on the world's own `WorkerPool`, whose
   threads the first query starts; with no thread it answers at once.

## Dependencies

- `acacia-navigation` (shared algorithms and runtime), `acacia-core`,
  `acacia-ecs`, `acacia-app` and `acacia-node` with `dimension-2d`,
  `acacia-api-desc`, `acacia-binary`; `acacia-physics2d` with
  `physics-2d`.
- Dependents: `acacia-navigation2d-ffi`, `acacia-navigation2d-editor`,
  `acacia-tilemap`, `acacia-runtime`, `acacia`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `physics-2d`: bakes static, non-trigger `Collider2D` shapes in as
  obstacles, filtered by `obstacle_layers`. Turned on by the
  `acacia-physics2d` features of `acacia-runtime` and `acacia`,
  and by `physics-2d` of `acacia-navigation2d-ffi`.
- `authoring`: forwards `authoring` to `acacia-navigation`, `acacia-app`,
  `acacia-binary`, `acacia-node` and `acacia-api-desc`, adds range
  attributes to the descriptors and implements
  `AuthoringSettingsProvider` for `NavigationSettings2D`. Turned on by the
  `editor-host` feature of `acacia-runtime`, by `acacia-editor-manifest`
  and by `acacia-navigation2d-editor`.

## Testing

- `src/tests/` covers `bake`, `bake_mesh`, settings, components, `nav_mesh`,
  node descriptors, query, warp, world and the obstacle system.
  `tests/integration/` runs apps for
  avoidance, scene bakes, debug draw, plugin registration and runtime
  bakes, and with `physics-2d` for collider obstacles.
- Bench: `navigation2d_hot_paths` (`navigation2d-hot-paths` in
  `benchmarks.toml`) counts bakes, moved obstacles, path queries and the
  frames of agents.
- Steps: `breadth.acacia-navigation2d` with `physics-2d`.

## Entry points

- `NavigationPlugin2D`, added by `acacia-runtime` and
  `acacia-editor-manifest` for the `acacia-navigation2d` package; `acacia`
  re-exports the crate as `navigation2d`.
- `engine::bake_scene` bakes a world's scene for one agent
  type on demand; `acacia-navigation2d-ffi` exposes it to scripts.
- `script`: opt-in script surface re-exporting 2D navigation components, `PathHandle2D`, bake and query types.
