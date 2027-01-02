# acacia-navigation3d-ffi

The C ABI that C# scripts use for 3D navigation: `extern "C"` exports over
`acacia-navigation3d`.

Package: `acacia-navigation3d`. Zone: runtime.

## Responsibilities

- Exports the settings of `NavMeshAgent3D`, `NavMeshObstacle3D`,
  `NavMeshSurface3D` and `OffMeshLink`, agent control, and path, sampling,
  raycast and reachability queries on `NavigationWorld3D`.
- Exports builders, tiled bakes, and tiled navmeshes with streaming.

## Layout

| Module | Responsibility |
|---|---|
| `agent`, `obstacle`, `surface`, `off_mesh_link` | `acacia_nav_agent3d_*`, `acacia_nav_obstacle3d_*`, `acacia_nav_surface3d_*`, `acacia_nav_off_mesh_link_*`; `FfiOffMeshLinkData` |
| `query` | `acacia_nav3d_find_path`, async path handles over `AsyncPathTable`, `FfiNavMeshHit3D`, `FfiNavRaycastHit3D` |
| `navigation_builder`, `bake_tiled` | `acacia_nav3d_builder_*` staging surfaces, obstacles, area modifiers, links and progress callbacks, single-mesh sync/async bakes (`acacia_nav3d_bake_handle_*`), incremental region rebake, and tiled bake results read tile by tile, every bake with the agent type of `NavigationSettings`; `FfiNavMeshBakeSettings3D` |
| `bake_error` | The `BakeError3D` of a refused bake, by position, for `acacia_nav3d_bake_last_error` |
| `handle`, `registry`, `streaming`, `world` | `FfiTileCoord`, `acacia_nav3d_tile_*`, `acacia_nav3d_tiled_*`, and `acacia_nav3d_tiled_query_*` over handle tables of decoded tiles, tiled navmeshes and independent queries; streaming policies, filesystem sources and ticks; `acacia_nav3d_world_register_tiled` |
| `navigation_debug`, `component_probe` | Loaded-navmesh stats (`FfiNavMeshStats3D`, `acacia_nav3d_loaded_agent_types`, `acacia_nav3d_get_stats`); kinds 56 to 58 for the agent, surface and obstacle components, 101 for the off-mesh link |
| `test_fixtures` | Test grid tile bake and free exports, with `test-fixtures` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-navigation3d-ffi` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. A tiled handle and `NavigationWorld3D` share one `TiledNavMesh`, so
   tiles loaded or streamed through the C ABI reach agents of that type.
   Registering a mesh hands the one it replaces back as a handle the caller
   destroys.
3. Streaming runs on one lazily built tokio runtime per process; on
   wasm32 it has one thread and refuses filesystem sources.
4. Agent mutations (`reset_path`, `warp`, `complete_off_mesh_link`) route
   through `acacia_navigation_ffi::query::agent_mutate` and
   `checked_write`. A warp moves the node through the script teleport, so it
   keeps its place among the script's other deferred writes.
5. The C ABI carries agent type and area ids as bare integers and wraps
   them in `NavAgentTypeId` and `NavAreaId` at the export.

## Dependencies

- `acacia-navigation3d`, `acacia-navigation`, `acacia-navigation-ffi`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`, `tokio`.
- Dependent: `acacia-runtime`.

## Features

- `test-fixtures`: the fixture exports the managed test suites call. Off
  in shipped builds; turned on by `test-fixtures` of `acacia-runtime`.

## Testing

- `src/tests/` covers agents, layouts, builders, tiled bakes and stats;
  `tests/integration/` covers queries, tiled handles and streaming.
- Steps: `breadth.acacia-navigation3d-ffi` with `test-fixtures`;
  `isolation.runtime-wasm-lint` lints the wasm32 build.

## Entry points

- The C exports, described in `crates/acacia-bindgen/api/navigation.toml`
  and `crates/acacia-bindgen/api/navigation_debug.toml`, and kept linked
  by `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
