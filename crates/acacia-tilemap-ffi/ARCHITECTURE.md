# acacia-tilemap-ffi

The C ABI that C# scripts use for 2D tilemaps: `extern "C"` exports over
`Tilemap2D` in `acacia-tilemap`, and a script-owned `TileData2D` codec.

Package: `acacia-tilemap`. Zone: runtime.

## Responsibilities

- Exports cell reads and writes, cell bounds, the projection, collision,
  navigation and property queries against the loaded `Tileset2D`, and
  world-to-cell conversion through the shared `Projection` math.
- Exports the `TileData2D` codec: decode, edit and encode asset bytes
  through `u64` handles.
- Holds no tilemap logic of its own.

## Layout

| Module | Responsibility |
|---|---|
| `cells`, `properties`, `coordinates` | Tiles, bounds, projection, collision and navigation checks; `bool`, `i64`, `f64` and string tile properties; `acacia_tilemap2d_tile_to_world` and `acacia_tilemap2d_world_to_tile` |
| `codec` | The `acacia_tilemap2d_tile_data_*` handle exports |
| `common`, `overlays`, `component_probe` | Tilemap and tileset lookup, tile id checks and the deferred-read path; a script's pending tile writes; the component-existence probe |
| `api/tilemap.toml` | The export descriptors `acacia-bindgen` reads through `API_SOURCE_DIRS` |

## Key types

- `TileData2D` handles: generational `u64` ids in a `SyncHandleTable`. Every
  call but `acacia_tilemap2d_tile_data_new`, `acacia_tilemap2d_tile_data_decode`
  and `acacia_tilemap2d_tile_data_dispose` fails `InvalidArgument` on id 0
  and `InvalidHandle` on a dead id.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Tile ids cross the boundary as `i32`, with `-1` for an empty cell; a
   write outside the tileset's range is `InvalidArgument`.
3. During script dispatch a tile write is recorded in the overlay
   (`overlay_record_tilemap_tile`) and queued with `push_world_command`;
   reads check the overlay first, so a script sees its own pending writes.
   A queued bounds edit that fails at the flush is dropped.
4. World conversion uses the tilemap's `WorldTransform2D`, the tileset's
   tile size and the world's `PixelsPerUnit`, as the renderer and collider
   generator do.

## Dependencies

- `acacia-tilemap` (`tilemap2d` only, default features off, as
  `tilemap_managed_server_features_are_data_only` in
  `crates/acacia-engine-packages` asserts), `acacia-render2d` (for
  `PixelsPerUnit`), `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`, `acacia-loader`, `acacia-binary`, `glam`;
  `acacia-ffi-abi` on Windows MSVC.
- Dependent: `acacia-script-cs`.

## Testing

- `tests/integration/ffi.rs` with a module per area (`bounds`, `codec`,
  `navigation`, `properties`); `domain_table_registers_every_no_mangle_export`
  holds invariant 1. `src/tests/` covers the probe and the overlay.
- `dotnet/Acacia/Engine/Tests/Tilemap2DApiTests.cs` checks the C# surface
  and its argument validation.
- Steps: `breadth.acacia-tilemap-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` installs the component probe; `acacia-script-cs` calls it
  from `crates/acacia-script-cs/src/package_ffi.rs`.
