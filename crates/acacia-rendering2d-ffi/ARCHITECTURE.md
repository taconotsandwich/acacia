# acacia-rendering2d-ffi

The C ABI that C# scripts use for the 2D renderer: `extern "C"` exports
for `Camera2D`, `SpriteRenderer`, `ParallaxLayer`, `SortingGroup`,
`SpriteMask`, and loaded `Sprite` and `TextureAtlas` assets from
`acacia-render2d`.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Exports `Camera2D` reads and writes through one `FfiCamera2D` record,
  `acacia_pixels_per_unit_get` over `PixelsPerUnit`, and screen-to-world,
  world-to-screen and fit-zoom conversions.
- Exports `SpriteRenderer` getters and setters for its
  sprite, custom material, colour, fill, flips, visibility, pivot mode,
  sort layer, sort order, draw mode, target size, filter mode override, and
  mask interaction, plus thread-local `SpriteRendererError` ordinal
  reporting.
- Exports `ParallaxLayer` scalar `FfiParallaxLayer` reads and
  writes, clock domain reads and writes, and thread-local
  `ParallaxLayerError` ordinal reporting.
- Exports `SortingGroup` sort layer/order reads and writes, and
  `SpriteMask` sprite handle, alpha cutoff, custom range flag, front/back
  sort bounds, and thread-local `SpriteMaskError` ordinal reporting.
- Exports atlas queries (width, height, filter mode, sprite count, names,
  ids, image) and a loaded sprite's atlas id, rect, trim rect, pivot,
  pixels per unit, border, premultiplied flag, filter and wrap modes.
- Registers the deferred camera write and the component probe (kinds
  32, 34, 87, 88, 89). A replaced 2D renderer's sort settings apply
  through the Camera2D settings hook `acacia-render2d` registers.
- Owns the descriptors `api/camera2d.toml`, `api/sprite_renderer.toml`,
  `api/parallax_layer.toml`, `api/sorting_group.toml`, and
  `api/sprite_mask.toml`; the atlas and sprite exports are described in
  `crates/acacia-bindgen/api`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `domain_ffi_exports!` table |
| `camera2d` | Camera exports and the deferred write; the `Camera2DError` of a refused call for `acacia_camera2d_last_error`; record conversion and validation (`src/camera2d/layout.rs`); conversions (`src/camera2d/projection.rs`) |
| `sprite_renderer` | Renderer exports: sprite, custom material, colour, properties (including mask interaction) and shared state reads |
| `parallax_layer` | Parallax layer checked scalar/clock reads and writes, and thread-local error ordinal |
| `sorting_group` | SortingGroup sort layer and sort order reads and writes |
| `sprite_mask` | SpriteMask sprite handle, checked alpha cutoff, custom range bounds, and thread-local error ordinal |
| `sprite`, `types` | Atlas and sprite asset exports; `FfiCamera2D`, `FfiParallaxLayer` |
| `overlays` | Pending camera, renderer, parallax, sorting group, and sprite mask values for read-your-writes |
| `component_probe`, `registration` | Probe (kinds 32, 34, 87, 88, 89); `register` |

## Key types

- `FfiCamera2D` and `FfiParallaxLayer`: POD records crossing the C ABI
  for `Camera2D` and `ParallaxLayer`, their layout asserted at compile
  time against the C# structs.
- `PendingCamera2D`, `PendingSpriteRenderer`, `PendingParallaxLayer`,
  `PendingSortingGroup`, and `PendingSpriteMask`: what a deferred
  callback has written and the flush has still to apply.

## Invariants and decisions

1. Writes validate first: zoom finite and positive, colours in `0..=1`,
   a viewport inside the normalized target, camera `FfiTextureRef` target
   (accepting empty, `Render`, or `RenderAsset`; refusing `R32Float` with
   `Unsupported`), known clear, scaling, framing, optional pixel snap and
   upscale filter modes (`255` = unset), positive reference resolution, a non-nil sprite id, flags
   of 0 or 1, known sprite draw, filter and mask interaction modes, finite
   non-negative sprite size, finite mask alpha cutoff in `0..=1`, finite
   parallax scroll/autoscroll, finite non-negative parallax repeat size,
   and valid clock names; sort layers and orders cross as `u8` and `i16`.
   A rejected write enqueues nothing.
2. In a deferred callback every write records an overlay and buffers a
   command, so the script reads its own writes, conversions included,
   before the flush applies them.
3. Setting a camera, sprite renderer, parallax layer, sorting group, or
   sprite mask requires an existing component.
4. Sprite and material setters on `SpriteRenderer` and `SpriteMask` load
   non-nil ids through the world's `AssetServer`, so the asset server
   tracks the handle; a nil id on `SpriteMask` or `SpriteRenderer`
   material clears its handle.

## Dependencies

- `acacia-render2d` (`render`), `acacia-render`, `acacia-app`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-loader`, `acacia-ecs`, `acacia-zone`, `acacia-core`.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/`: camera records and exports, parallax layer exports,
  sorting group exports, sprite mask and mask interaction exports,
  overlays, the probe. `tests/integration/`: renderer setters and
  getters, colour, deferred reads, and that the export table
  names every export.
- Steps: `breadth.acacia-rendering2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from the descriptors.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-rendering2d` feature.
