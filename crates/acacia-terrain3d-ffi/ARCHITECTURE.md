# acacia-terrain3d-ffi

The C ABI that C# scripts use for 3D heightmap terrain: `extern "C"`
exports over the `Terrain3D` queries, settings, script-supplied tiles and
editor brushes of `acacia-terrain`.

Package: `acacia-terrain3d`. Zone: runtime.

## Responsibilities

- Exports sampling, raycasts, terrain metadata, the clipmap, collision and
  streaming settings, tile content and lifecycle, and the brush strokes.
  Holds no terrain logic: the brushes are `acacia-terrain`'s `authoring`
  tools.

## Layout

| Module | Responsibility |
|---|---|
| `queries` | Height, normal, splat and hole sampling and `acacia_terrain3d_raycast`, over the `TerrainSurface` gathered from the root and its `TerrainTile` children |
| `metadata`, `settings` | Grid, resolution and physics accessors; `FfiTerrainSettings` read and write |
| `tile_content` | `acacia_terrain3d_create_tile`, `acacia_terrain3d_update_tile`, height reads and writes, tile state and release |
| `editor` | The `acacia_terrain3d_editor_*` brush strokes (`authoring`) |
| `component_probe`, `ffi_types` | The component-existence probe; `src/ffi_types_terrain3d.rs`, written by `acacia-bindgen` from `api/terrain.toml` |

## Key types

- `FfiTerrainSettings` and `FfiTerrainPhysics`: the generated settings
  and physics records.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`; brush exports are listed under `authoring`.
2. Brushes compile only with `authoring`, and `acacia-bindgen` retains
   them only under `internal-terrain-authoring`, so a game carries the
   sampling ABI without brush tools.
3. Tile edits clone the tile's `TerrainTileData`, run the tool on the copy, swap
   it back with `Handle::reload_with` and mark `dirty_region`; the asset
   is never mutated in place.
4. Settings reads and writes go through `acacia_scripting_core::checked_write`
   with `acacia_terrain::engine::terrain3d::{check_set_terrain_settings,
   apply_set_terrain_settings}`, checking against the deferred overlay.
5. The queries and the tile writes run the code the Rust script twins run:
   `TerrainSurface`, and `check_tile_content`, `check_tile_cell_unlisted`,
   `fill_script_tile`, `replace_tile_content` and `release_script_tile`, whose
   `TerrainTileError` maps to a status and the last error. A script tile
   fills only an empty unlisted cell, becomes `Active` at once and sets
   `TerrainTile::scripted`; updating a listed cell changes the running copy
   only, and release takes only script-created tiles. Height sampling
   never returns the collider's hole sentinel. A tile write takes its
   hole flags as one byte a texel, row by row, and reads any byte but 0
   as a hole; `Terrain3D.cs` sends 1 or 0.
6. `acacia_terrain3d_get_physics` reads `Terrain3D::friction`,
   `restitution` and `collision_filter`, the accessors Rust scripts
   call, so both languages read one implementation. `FfiTerrainPhysics`
   carries the filter as `collision_membership` and `collision_mask`,
   the spelling of the 3D collider's C ABI.

## Dependencies

- `acacia-terrain` (`terrain3d`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-loader`, `acacia-core`. Dependent: `acacia-runtime`.

## Features

- `authoring`: the brush exports; `acacia-runtime` turns it on through
  `internal-terrain-authoring`.

## Testing

- `tests/integration/main.rs` (requires `authoring`, since the export
  scan is textual) `include!`s one file per area: sampling, editor, tiles,
  settings, arguments. `domain_table_registers_every_no_mangle_export`
  holds invariant 1.
- `tests/terrain_scripting/` drives the terrain sampling, physics,
  settings, streaming-source and tile exports from C# via
  `acacia-script-cs::test_harness` and `ScriptTestAssembly`; `holes.rs`
  compares the hole flags a script writes with each tile's `HoleMask`.
- Steps: `breadth.acacia-terrain3d-ffi` (with `authoring`),
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` registers requested assets, installs the component probe and
  retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
