# acacia-navigation3d

3D navigation: Recast-style voxel navmesh baking, hierarchical path
queries, tiled navmeshes with async streaming, runtime obstacle carving,
off-mesh links, the surface, agent, obstacle and area-modifier components,
and `NavigationPlugin3D`, which schedules the 3D systems on the shared
navigation runtime.

Package: `acacia-navigation3d`. Zone: runtime.

## Responsibilities

- Owns `NavMesh3D` and `NavMeshQuery3D` (paths, sampling, raycasts,
  reachability), one per agent type, held by `NavigationWorld3D`.
- Owns the bake: `NavMeshBuilder3D` turns triangle surfaces, obstacles,
  area modifiers and `OffMeshLink`s into a navmesh, whole, per agent type,
  on a shared worker, or split into tiles; `rebake_region` rebakes one box.
- Owns the binary formats: ANAV for a whole navmesh, ATIL for one tile.
- Owns `TiledNavMesh` and the tile streaming policies.
- Owns `NavMeshSurface3D`, `NavMeshAgent3D`, `NavMeshObstacle3D`, `NavMeshAreaModifier`,
  `OffMeshLink` and `NavMeshSource3D`, the five node descriptors, `navigation3d` settings and the 3D systems.
- Uses the shared corridor search, funnel, avoidance, area costs and debug
  buffer of `acacia-navigation`. Holds no C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `bake` | `NavMeshBuilder3D`, `NavMeshBakeSettings3D`, `BakeError3D`, `BakeHandle`, `TiledBakeOutput`, progress through `BakeStage`, `BakeProgress` and `BakeProgressCallback`; the stage modules, incremental rebakes and runtime carving |
| `nav_mesh`, `bvh`, `cluster` | `NavMesh3D`, `NavMeshPolygon3D` and `NavMeshStats3D`; `NavBvh`, the polygon BVH; the cluster index for hierarchical search |
| `pathfind` | The hierarchical corridor search, flat A* and funnel smoothing |
| `query` | `NavMeshQuery3D`, `NavMeshHit3D`, `NavRaycastHit3D` |
| `resources` | `NavigationWorld3D`, `Avoidance3D`, `PathHandle3D`, `bake_all_from_world` |
| `serialize` | `read_nav_mesh` and `write_nav_mesh` for the ANAV format (`MAGIC`, `NAVIGATION_MESH_VERSION`) |
| `tiled`, `tiled_streaming` | `TileCoord`, `format` (`NavMeshTile`, `read_tile`, `write_tile`), `mesh::TiledNavMesh`, `query::TiledNavMeshQuery` and its `TiledNavMeshHit`, `raycast`, `path`, `partition`, `tile_bvh`; `TileSource`, `FilesystemTileSource`, `TileStreamingPolicy`, `TileRetryPolicy` |
| `obstacle`, `off_mesh_link`, `events` | `ObstacleShape3D`, `ObstacleVolume`, `NavigationObstacleObservations`; `OffMeshLink`; `OffMeshLinkTraversal` |
| `components`, `source`, `node_descriptors`, `settings` | The four node components, `NavMeshSource3D`, the five descriptor functions, `NavigationSettings3D` (`auto_bake`, `bake`) |
| `systems`, `runtime` | Async revision-driven auto bake, area-cost sync, obstacles, agents, RVO, debug draw, empty-surface warn-once (`CHECK_EMPTY_NAV_SURFACES_3D_SET`); installing the world once per app |
| `warp` | `NavMeshAgent3D::warp`: the nearest walkable point, the teleport of the node and the cleared path |
| `plugin` | `NavigationPlugin3D`, `register_navigation_3d_components`, `register_navigation_3d_node_descriptors` |
| `src/engine.rs` | Engine-internal APIs for `NavigationWorld3D`, `NavMeshBuilder3D`, `NavMeshTile`, `TiledNavMesh`, `owning_nav_surface_3d`, pending-source tracking and the two halves of a warp the C ABI defers |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `NavigationWorld3D`: the loaded navmeshes and queries keyed by agent
  type, the agent types and area definitions, the base meshes carving
  starts from, the last seen obstacle positions, a dirty flag and a
  generation per agent type, the area costs synced last, and an optional
  `TiledNavMesh` per agent type.
- `NavMesh3D`: polygons with up to six vertices, detail triangles, area
  ids, off-mesh links, a `NavBvh`, and the cluster ids and portals of the
  hierarchical search. Queries share it through an `Arc`.
- `NavMeshBuilder3D`: the bake input and its stages. `bake_tiled` bakes
  the whole surface, then partitions the result into tiles, so tile seams
  match the full bake.
- `TiledNavMesh`: tiles keyed by `TileCoord`, knit together for cross-tile
  queries, with a generation and the streaming state driven by
  `tick_streaming`. Each load and unload links the portals into and out
  of the tile to the polygons across them, so a path search reads a link.

## Flow

1. `NavigationPlugin3D::build` registers the components and descriptors,
   inserts a `NodeComponentRegistry` when the app has none, and installs
   the world once per app: `install_navigation_runtime`,
   `NavigationSettings3D`, `NavigationWorld3D`, `Avoidance3D`,
   `NavigationObstacleObservations` and the `OffMeshLinkTraversal` event.
2. In `EarlyUpdate`, `sync_area_costs_system_3d` copies `NavAreaCosts`
   into the world and its queries.
3. In `FixedUpdate`: `auto_bake_system_3d` tracks scene revisions via `ChangeReader` and removal hooks (moving transforms dirty once after 30 quiet fixed ticks; other edits start at once), stages at most one async worker batch into `in_flight` (applied no earlier than the next tick), loads finished results unless `auto_bake` was turned off, the agent type was removed or another caller loaded/unloaded that mesh meanwhile, and never unloads script-loaded meshes on empty scenes; `reset_navigation_obstacles_system` clears observations and avoidance walls; `nav_mesh_obstacle_system_3d` observes obstacles and rebuilds walls; `apply_navigation_obstacles_system` recarves dirty navmeshes; `nav_mesh_agent_system_3d` plans and steers; `rvo_step_system_3d` steps avoidance and `rvo_system_3d` moves the agents.
4. In `PreRender`, `nav_debug_draw_nav_mesh_3d` and `nav_debug_draw_3d`
   fill `NavDebugDrawBuffer`, and `CHECK_EMPTY_NAV_SURFACES_3D_SET` warns
   once per active `NavMeshSurface3D` that settles with no non-empty source.
5. A bake runs voxelize, regions (watershed, monotone on small grids),
   contours (Douglas-Peucker), polygons (ear clipping, convex merge,
   adjacency), then detail, and builds the BVH and the cluster index.

## Invariants and decisions

1. `find_corridor` runs flat A* when both ends share a cluster, else A*
   over cluster portals refined by flat A* per cluster. The portal
   heuristic is scaled by the cheapest positive area cost, capped at 1,
   so it stays admissible.
2. Clusters come from a BFS over the final polygon graph, not the bake
   regions, so hand-built meshes cluster the same way.
3. Loading, unloading, recarving or clearing the carving of a navmesh
   bumps its generation. An agent whose path comes from another
   single-mesh or tiled generation drops it and finds a fresh one. Which
   tick an automatic worker mesh arrives on depends on the worker; games
   needing deterministic or rollback tick parity turn `auto_bake` off and
   call synchronous `bake_scene`.
4. An obstacle marks every navmesh dirty when it first appears with
   carving on, disappears, or moves past its `carve_move_threshold`.
   Carving subtracts each footprint, grown by the agent radius, from the
   base polygons it overlaps in XZ and height, and rebuilds adjacency.
5. `find_path`, and `find_path_async` on the world's `WorkerPool`, use the
   tiled navmesh when one is registered for the agent type, and so do
   `sample_position`, `is_reachable` and `raycast`, which ends at an unloaded
   tile and answers `None` only when the whole way is walkable. A `TiledNavMeshQuery` starts with the
   area costs it is given and keeps its own from then on.
6. A failed bake in `bake_all_from_config` leaves the loaded navmesh in
   place. An empty agent type list in the config bakes every type the
   world knows.
7. `TileSource` returns a boxed future, so sources stay object-safe. Past the tile budget, streaming evicts the least recently
   used tiles outside the prefetch radius, ordered by a counter, not by
   clock time.
8. An agent reaching an off-mesh link stops, sends
   `OffMeshLinkTraversal`, and waits for `complete_off_mesh_link`.
9. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).

## Dependencies

- `acacia-navigation` (shared algorithms and runtime), `acacia-core`,
  `acacia-ecs`, `acacia-app` and `acacia-node` with `dimension-3d`,
  `acacia-api-desc`, `acacia-binary`; `tokio` for tile streaming.
- Dependents: `acacia-navigation3d-ffi`, `acacia-navigation3d-editor`,
  `acacia-rendering-editor`, `acacia-render3d` (`navigation-3d`),
  `acacia-tilemap3d`, `acacia-runtime`, `acacia`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `authoring`: forwards `authoring` to `acacia-navigation`, `acacia-app`,
  `acacia-binary`, `acacia-node` and `acacia-api-desc`, adds range
  attributes to the descriptors and implements
  `AuthoringSettingsProvider` for `NavigationSettings3D`. Turned on by the
  `editor-host` feature of `acacia-runtime`, by `acacia-editor-manifest`,
  `acacia-navigation3d-editor` and `acacia-rendering-editor`.

## Testing

- `src/tests/` covers bake, BVH, clusters, components, events, `nav_mesh`,
  node descriptors, obstacles, pathfinding, queries, resources,
  serialization, systems, tiles and tile streaming.
- `tests/integration/` runs bakes and rebakes, carving, hierarchical and
  async pathfinding, agents, avoidance, off-mesh links, tiles, streaming,
  the binary format, and stress and property tests. The symmetric RVO
  square is an `insta` snapshot under `tests/integration/snapshots/`.
- `benches/navigation_hot_paths.rs` times avoidance, pathfinding, bakes,
  carving, rebakes and tiled paths.
- Steps: `breadth.acacia-navigation3d`; `tilemap.tilemap3d-navigation`
  runs the 3D tilemap navigation tests in `acacia-tilemap3d`.

## Entry points

- `NavigationPlugin3D` (`acacia-runtime`, `acacia-editor-manifest`, `acacia::navigation3d`).
- `bake_all_from_world` collects a world's off-mesh links and area modifiers and bakes every configured agent type.
- `script`: opt-in script surface re-exporting 3D navigation components, `NavPath3D`, `PathHandle3D`, bake, query and tiled navmesh types.
