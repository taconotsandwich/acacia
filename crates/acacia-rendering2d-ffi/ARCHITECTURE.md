# acacia-rendering2d-ffi

The C ABI that C# scripts use for the 2D renderer: `extern "C"` exports
for `Camera2D`, the `SpriteRenderer` component, and loaded `Sprite` and
`TextureAtlas` assets from `acacia-render2d`.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Exports `Camera2D` reads and writes through one `FfiCamera2D` record,
  and screen-to-world, world-to-screen and fit-zoom conversions.
- Exports `SpriteRenderer` add and remove, and getters and setters for
  its sprite, colour, fill, flips, visibility and sorting order.
- Exports atlas queries (sprite count, names, ids, image) and a loaded
  sprite's atlas id and pixels per unit.
- Registers the deferred camera write and the component probe. A
  replaced 2D renderer's sort settings apply through the Camera2D
  settings hook `acacia-render2d` registers, not here.
- Owns the descriptors `api/camera2d.toml` and
  `api/sprite_renderer.toml`; the atlas and sprite exports are described
  in the core catalog, `crates/acacia-bindgen/api`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `domain_ffi_exports!` table |
| `camera2d` | Camera exports and the deferred write; record conversion and validation (`src/camera2d/layout.rs`); conversions (`src/camera2d/projection.rs`) |
| `sprite_renderer` | Renderer exports: lifecycle, sprite, colour, properties and shared state reads |
| `sprite`, `types` | Atlas and sprite asset exports; `FfiCamera2D` |
| `overlays` | Pending camera and renderer values for read-your-writes |
| `component_probe`, `registration` | Probe; `register` |

## Key types

- `FfiCamera2D`: zoom, background colour, normalized viewport, target
  texture, zone anchor and layers, culling mask, priority, clear mode,
  the renderer asset id, scaling mode, framing mode, pixel snap mode and
  reference resolution.
- `PendingCamera2D` and `PendingSpriteRenderer`: what a deferred
  callback has written and the flush has still to apply.

## Invariants and decisions

1. Writes validate first: zoom finite and positive, colours in `0..=1`,
   a viewport inside the normalized target, known clear, scaling,
   framing and pixel snap modes, positive reference resolution, a
   non-nil sprite id, flags of 0 or 1, and a sorting order that fits
   `i16`. A rejected write enqueues nothing.
2. In a deferred callback every write records an overlay and buffers a
   command, so the script reads its own writes, conversions included,
   before the flush applies them.
3. Setting a camera requires an existing `Camera2D`; adding a renderer
   to an entity that has one returns `AlreadyExists`.
4. A sprite setter loads through the world's `AssetServer`, so the
   asset server tracks the handle.

## Dependencies

- `acacia-render2d` (`render`), `acacia-render`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-loader`, `acacia-ecs`, `acacia-core`.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/`: camera records and exports, overlays, the probe.
  `tests/integration/`: renderer setters and getters, colour, lifecycle,
  deferred reads, and that the export table names every export.
- Steps: `breadth.acacia-rendering2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from the descriptors.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-rendering2d` feature.
