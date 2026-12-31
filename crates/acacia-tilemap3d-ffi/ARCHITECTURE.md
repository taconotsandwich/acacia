# acacia-tilemap3d-ffi

The C ABI that C# scripts use for 3D tilemaps: `extern "C"` exports over
`Tilemap3D` in `acacia-tilemap3d`, and a script-owned `TileData3D` codec.

Package: `acacia-tilemap3d`. Zone: runtime.

## Responsibilities

- Exports cell reads and writes, box fills, bounds edits, the tilemap-wide
  settings (including `auto_tile_seed`), single and batch auto-tile paint and
  erase, collision and property queries against the loaded `Tileset3D`, the
  cells around a cell, coordinate conversion and raycasts.
- Exports the `TileData3D` codec: decode, edit, raycast and encode asset
  bytes through `u64` handles.
- Holds no tilemap logic of its own.

## Layout

| Module | Responsibility |
|---|---|
| `cells`, `settings`, `auto_tile` | Tiles, box fill, used cells, bounds and the scene-tile instance of a cell (`acacia_tilemap3d_instance_at`); cell size, tile anchor, shadow casting mode, receive shadows, cell layout, stagger, hex side and auto-tile seed; single and batch auto-tile paint and erase with typed `AutoTileFfiError` out-codes |
| `coordinates`, `properties` | Cell, local and world conversion, neighbours and the world raycast; collision and typed property queries |
| `codec` | The `acacia_tilemap3d_tile_data_*` handle exports |
| `common`, `pending`, `component_probe` | Lookup, argument checks and the apply-or-queue path; a script's pending cell writes; the component-existence probe |
| `api/tilemap3d.toml` | The export descriptors `acacia-bindgen` reads through `API_SOURCE_DIRS` |

## Key types

- `TileData3D` handles: generational `u64` ids in a `SyncHandleTable`.
  Every call but `acacia_tilemap3d_tile_data_new`,
  `acacia_tilemap3d_tile_data_decode` and
  `acacia_tilemap3d_tile_data_dispose` fails `InvalidArgument` on id 0 and
  `InvalidHandle` on a dead id.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Cells cross as three `i32`s, tile ids as `i32` with `-1` for empty, and
   orientations as their `u8` index below 24. Shadow casting mode, cell
   layout and stagger cross as `u8` codes in variant order; an unknown code is
   `InvalidArgument`. A real id is checked against
   the loaded tileset; clearing a cell needs no tileset.
3. An edit is checked against the committed component, then applied, or
   queued with `push_world_command` during script dispatch. `pending`
   records what queued writes, fills, clears and resizes leave in each
   settings go through `acacia_scripting_core::checked_write` with
   `acacia_tilemap3d::engine` check/apply hooks so deferred reads
   observe queued writes. A queued edit whose entity or component is gone at
   the flush is dropped.
4. Coordinates and raycasts read the committed component and its world
   pose, through the same math as the renderer and the chunk colliders.
   The pose comes from `world_transform_3d` in `acacia-scripting-core`, so
   it shows moves made since propagation.
5. A refused cell edit sets the reason as the last error: bounds grown
   past `i32` are `InvalidArgument`, a fill whose chunks cannot be
   allocated is `InternalError`, as in `acacia-tilemap2d-ffi`.

## Dependencies

- `acacia-tilemap3d` (default features off), `acacia-tilemap-core`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`, `acacia-loader`, `acacia-binary`, `glam`;
  `acacia-app` and `acacia-node` (`dimension-3d`, `authoring`) in tests
  only.
- Dependent: `acacia-runtime` (its `acacia-tilemap3d` feature).

## Testing

- `tests/integration/tilemap3d_ffi.rs` with `auto_tile`, `codec`, `layout`,
  `queries` and `settings`; `ffi_domain_table_registers_every_no_mangle_export`
  holds invariant 1. `src/tests/component_probe.rs` covers the probe.
- `dotnet/Acacia/Engine/Tests/Tilemap3DApiTests.cs` checks the C# surface.
- Steps: `breadth.acacia-tilemap3d-ffi`, `tilemap.tilemap3d-ffi`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` registers requested assets, installs the component probe and
  retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
