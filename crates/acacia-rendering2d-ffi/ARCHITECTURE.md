# acacia-rendering2d-ffi

The C ABI that C# scripts use for the 2D renderer: `extern "C"` exports
for `Camera2D`, `SpriteRenderer`, `ParallaxLayer`, and loaded `Sprite` and
`TextureAtlas` assets from `acacia-render2d`.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Exports `Camera2D` reads and writes through one `FfiCamera2D` record,
  and screen-to-world, world-to-screen and fit-zoom conversions.
- Exports `SpriteRenderer` add and remove, getters and setters for its
  sprite, colour, fill, flips, visibility, sort layer, sort order, draw
  mode, target size and filter mode override, and thread-local
  `SpriteRendererError` ordinal reporting.
- Exports `ParallaxLayer` add, remove, scalar `FfiParallaxLayer` reads and
  writes, clock domain reads and writes, and thread-local
  `ParallaxLayerError` ordinal reporting.
- Exports atlas queries (sprite count, names, ids, image) and a loaded
  sprite's atlas id and pixels per unit.
- Registers the deferred camera write and the component probe. A
  replaced 2D renderer's sort settings apply through the Camera2D
  settings hook `acacia-render2d` registers, not here.
- Owns the descriptors `api/camera2d.toml`, `api/sprite_renderer.toml`,
  and `api/parallax_layer.toml`; the atlas and sprite exports are
  described in the core catalog, `crates/acacia-bindgen/api`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `domain_ffi_exports!` table |
| `camera2d` | Camera exports and the deferred write; record conversion and validation (`src/camera2d/layout.rs`); conversions (`src/camera2d/projection.rs`) |
| `sprite_renderer` | Renderer exports: lifecycle, sprite, colour, properties and shared state reads |
| `parallax_layer` | Parallax layer lifecycle, checked scalar/clock reads and writes, and thread-local error ordinal |
| `sprite`, `types` | Atlas and sprite asset exports; `FfiCamera2D`, `FfiParallaxLayer` |
| `overlays` | Pending camera, renderer, and parallax values for read-your-writes |
| `component_probe`, `registration` | Probe; `register` |

## Key types

- `FfiCamera2D` and `FfiParallaxLayer`: POD records crossing the C ABI
  for `Camera2D` (zoom, background colour, viewport, target texture,
  zone anchor/layers, culling mask, priority, clear mode, renderer id,
  scaling/framing/pixel-snap modes, reference resolution, upscale filter
  and smooth camera) and `ParallaxLayer` (`scroll_factor`, `repeat_size`,
  `autoscroll`).
- `PendingCamera2D`, `PendingSpriteRenderer`, and `PendingParallaxLayer`:
  what a deferred callback has written and the flush has still to apply.

## Invariants and decisions

1. Writes validate first: zoom finite and positive, colours in `0..=1`,
   a viewport inside the normalized target, known clear, scaling,
   framing, pixel snap and upscale filter modes, positive reference
   resolution, a non-nil sprite id, flags of 0 or 1, known sprite draw
   and filter modes, finite non-negative sprite size, finite parallax
   scroll/autoscroll vectors, finite non-negative parallax repeat size,
   and valid clock names; the sort layer and order cross as their own
   `u8` and `i16`. A rejected write enqueues nothing.
2. In a deferred callback every write records an overlay and buffers a
   command, so the script reads its own writes, conversions included,
   before the flush applies them.
3. Setting a camera requires an existing `Camera2D`; adding a renderer
   or parallax layer to an entity that has one returns `AlreadyExists`.
4. A sprite setter loads through the world's `AssetServer`, so the
   asset server tracks the handle.

## Dependencies

- `acacia-render2d` (`render`), `acacia-render`, `acacia-app`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-loader`, `acacia-ecs`, `acacia-core`.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/`: camera records and exports, parallax layer exports,
  overlays, the probe. `tests/integration/`: renderer setters and
  getters, colour, lifecycle, deferred reads, and that the export table
  names every export.
- Steps: `breadth.acacia-rendering2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from the descriptors.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-rendering2d` feature.
