# acacia-navigation2d-ffi

The C ABI that C# scripts use for 2D navigation: `extern "C"` exports over
the agents, queries and navmesh builder of `acacia-navigation2d`.

Package: `acacia-navigation2d`. Zone: runtime.

## Responsibilities

- Exports the settings of `NavMeshAgent2D`, `NavMeshObstacle2D` and
  `NavMeshSurface2D`, agent control and state, path queries (sync and
  async), sampling, raycasts and reachability on `NavigationWorld2D`, and
  navmesh building and scene bakes.
- Builds on `acacia-navigation-ffi`; bakes and queries run in the 2D crate.

## Layout

| Module | Responsibility |
|---|---|
| `agent`, `obstacle`, `surface` | `acacia_nav_agent2d_*`, `acacia_nav_obstacle2d_*`, `acacia_nav_surface2d_*`: settings and lists, destination, `move_by`, warp, velocities, path state |
| `query` | `acacia_nav2d_find_path`, the async path handles over `AsyncPathTable`, `FfiNavMeshHit2D`, `FfiNavRaycastHit2D`, sampling, raycast, reachability |
| `builder` | `acacia_nav2d_builder_*` over handle-keyed `NavMeshBuilder2D`s, `FfiNavMeshBakeSettings2D`, `acacia_nav2d_bake_scene` |
| `bake_error` | The `BakeError2D` of a refused bake, by position, for `acacia_nav2d_bake_last_error` |
| `navigation_debug` | Loaded-navmesh stats (`FfiNavMeshStats2D`, `acacia_nav2d_loaded_agent_types`, `acacia_nav2d_get_stats`) |
| `component_probe` | Kinds 62 to 64 for the agent, surface and obstacle components |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `acacia-navigation2d-ffi` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. A builder bake takes the agent type from `NavigationSettings`, or the
   default agent type when none is configured, and loads the result into
   `NavigationWorld2D` with the current `NavAreaCosts`, inserting the
   world when it is missing.
3. Agent mutations (`reset_path`, `warp`) route through
   `acacia_navigation_ffi::query::agent_mutate` and `checked_write`. A warp
   moves the node through the script teleport, so it keeps its place among
   the script's other deferred writes.
4. The C ABI carries agent type and area ids as bare integers and wraps
   them in `NavAgentTypeId` and `NavAreaId` at the export.

## Dependencies

- `acacia-navigation2d`, `acacia-navigation`, `acacia-navigation-ffi`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`. Dependent: `acacia-runtime`.

## Features

- `physics-2d`: turns on `physics-2d` of `acacia-navigation2d`, so scene
  bakes include static colliders. Turned on by the `acacia-physics2d`
  feature of `acacia-runtime`.

## Testing

- `src/tests/` drives the exports against 2D worlds: status codes and
  layouts, queries, async handles, agents, and builder bakes.
- Steps: `breadth.acacia-navigation2d-ffi`.

## Entry points

- The C exports, described in `crates/acacia-bindgen/api/navigation.toml`
  and `crates/acacia-bindgen/api/navigation_debug.toml`, and kept linked
  by `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
