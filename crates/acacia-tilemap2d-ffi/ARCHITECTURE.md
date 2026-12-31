# acacia-tilemap2d-ffi

The C ABI that C# scripts use for 2D tilemaps: `extern "C"` exports over
`Tilemap2D` in `acacia-tilemap`, and a script-owned `TileData2D` codec.

Package: `acacia-tilemap`. Zone: runtime.

## Responsibilities

- Exports cell reads and writes, cell bounds, the cell layout (projection,
  stagger and hex side length) to read and set, collision, navigation and
  property queries against the loaded `Tileset2D`, the cells around a cell,
  world- and local-to-cell conversion through `Tilemap2D`'s own cell math,
  auto-tile seed and single/batch auto-tile paint and erase, and the tint: a
  cell's palette index, the tint palette and the layer color.
- Exports the `TileData2D` codec: decode, edit and encode asset bytes
  through `u64` handles.
- Holds no tilemap logic of its own.

## Layout

| Module | Responsibility |
|---|---|
| `cells`, `properties`, `coordinates` | Tiles, bounds, the scene-tile instance of a cell (`acacia_tilemap2d_instance_at`), collision and navigation checks; `bool`, `i64`, `f64` and string tile properties; cell to world and to local space, both ways, and `acacia_tilemap2d_neighbors` |
| `layout` | The projection, stagger axis, stagger index and hex side length, read and set through `Tilemap2D`'s setters |
| `codec` | The `acacia_tilemap2d_tile_data_*` handle exports |
| `auto_tile` | `acacia_tilemap2d_{get,set}_auto_tile_seed` and `acacia_tilemap2d_{set,erase}_auto_tile{,s}` with typed `AutoTileFfiError` out-codes and deferred overlay read-through |
| `tint` | `acacia_tilemap2d_set_tint`, the layer color and the tint palette, checked through `acacia_tilemap::engine::tilemap2d` |
| `common`, `overlays`, `component_probe` | Tilemap and tileset lookup, tile id, flip bit and tint checks, the deferred-read and deferred-write paths; a script's pending tile, color, palette and layout writes; the component-existence probe |
| `api/tilemap.toml` | The export descriptors `acacia-bindgen` reads through `API_SOURCE_DIRS` |

## Key types

- `TileData2D` handles: generational `u64` ids in a `SyncHandleTable`. Every
  call but `acacia_tilemap2d_tile_data_new`, `acacia_tilemap2d_tile_data_decode`
  and `acacia_tilemap2d_tile_data_dispose` fails `InvalidArgument` on id 0
  and `InvalidHandle` on a dead id.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. A cell crosses the boundary as an `i32` tile id, `-1` for an empty
   cell, a `u8` of flip bits (horizontal 1, vertical 2, diagonal 4) and a
   `u8` tint palette index, built and read through `TileCell2D`. A write
   outside the tileset's range, other flip bits, or flips or a tint on a
   clear is `InvalidArgument`. Colors cross as sRGB `Color`s; a palette of
   more than 256 is refused before it is read.
3. During script dispatch a tile write, flips and tint included, is recorded
   in the overlay (`overlay_record_tilemap_tile`) and queued with
   `push_world_command`, as are the layer color, the tint palette and the
   layout settings; reads check the overlay first, so a script sees its own
   pending writes. A queued bounds edit that fails at the flush is dropped.
   A layout write lands through `Tilemap2D`'s setter, which marks the
   colliders and the drawn cells for rebuild.
4. World and local conversion use the projection and stagger, the
   tileset's tile size and the world's `PixelsPerUnit`, as the renderer and
   collider generator do; during dispatch they use the committed layout,
   not a pending write. World conversion adds the pose from
   `world_transform_2d` in `acacia-scripting-core`, so it shows moves made
   since propagation.

## Dependencies

- `acacia-tilemap` (`tilemap2d` only, default features off, as
  `tilemap_managed_server_features_are_data_only` in
  `crates/acacia-engine-packages` asserts), `acacia-tilemap-core`,
  `acacia-render2d` (for
  `PixelsPerUnit`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `acacia-loader`,
  `acacia-binary`, `glam`; `acacia-app` and `acacia-node` (`authoring`)
  in tests only.
- Dependent: `acacia-runtime`.

## Testing

- `tests/integration/ffi.rs` with a module per area (`auto_tile`, `bounds`,
  `codec`, `layout`, `navigation`, `properties`, `tint`); `domain_table_registers_every_no_mangle_export`
  holds invariant 1. `src/tests/` covers the probe and the overlay.
- `dotnet/Acacia/Engine/Tests/Tilemap2DApiTests.cs` checks the C# surface
  and its argument validation; `TileCell2DTests.cs` the cell value, its
  flip bits and its tint; `TileData2DTests.cs` the codec through the exports.
- Steps: `breadth.acacia-tilemap2d-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` registers requested assets, installs the component probe and
  retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
