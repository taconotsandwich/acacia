# acacia-render2d

The 2D renderer: `Camera2D`, sprite and atlas assets, the
`SpriteRenderer` component and its sort markers, and the one
painter-ordered pass (`AcaciaSpritesFeature`) that draws sprites and the 2D
draws other packages contribute.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Owns the 2D data surface, usable without a GPU (`asset-data`):
  `Sprite`, `TextureAtlas`, `SpriteMesh`, their stored forms and loaders,
  and `PixelsPerUnit`.
- Owns the 2D components: `Camera2D`, `SpriteRenderer`, `YSort`,
  `IsometricSort`, `ParallaxLayer` (`ParallaxLayerError`), `ParallaxOffset`
  and runtime `ParallaxPhase`, with their node descriptors.
- Maintains a persistent GPU sprite table (`SpriteGpuTable`) from ECS
  changes, culls, sorts and packs visible sprites on the GPU
  (`sprite_cull.wgsl` + `acacia-render`'s `KeyedSort`), and draws them
  via indirect slices in `acacia::sprites` (`SPRITES_FEATURE_ID`).
- Draws the sprites a 3D camera sees among its meshes in
  `acacia::world_sprites` (`WORLD_SPRITES_FEATURE_ID`), with their motion
  vectors.
- Renders one job per active `Camera2D`, alone or among the `Camera3D`
  jobs of a mixed composition.
- With `lighting-2d`, draws lit sprites into colour and normal targets
  for `acacia-light2d`, and feeds it the camera's world viewport.

## Layout

| Module | Responsibility |
|---|---|
| `sprite_asset`, `loader`, `atlas_loader`, `units`, `serde_helpers` | Asset types and loaders; the data surface, with a stand-in that loads an atlas's texture without pixels in a world without presentation |
| `camera2d`, `camera2d_serde`, `camera_selection`, `camera_viewports` | `Camera2D` (virtual resolution, framing, upscale filter, smooth subpixel camera with capture-cropped visible projections, and pixel snapping), screen and world conversions, `ExclusiveCamera2D`, `Render2DView`, framed `CameraViewportProviders` |
| `renderer`, `sprite_renderer_serde`, `sort`, `sort_serde`, `parallax`, `visibility` | `SpriteRenderer`, sort markers and `sprite_sort_key`, `ParallaxLayer` repeat/autoscroll and `ParallaxOffset`, `VisibilityBitset2D` |
| `effective_sprite` | `EffectiveSpriteRegistry`, the sprite override hook |
| `render_feature` | `collect_sprites` (on-demand CPU inspection), `cull_2d_entities` (`Camera2D` script culler); `feature` (`AcaciaSpritesFeature`, `AcaciaWorldSpritesFeature`), `sprite_batch` (indirect slice and fallback submission), `contributor` (`RenderDrawRegistry2D`), `motion` and `world_lighting` |
| `gpu_table`, `gpu_cull` | Persistent `SpriteGpuTable` (`GpuSpriteRecord`) with incremental ECS sync and retained extra slots for repeating parallax layers in `gpu_table::sync`; `SpriteGpuCuller`, indirect slice schedule and bindless draw buffers |
| `frame_prep`, `atlas_index`, `atlas_upload`, `instance`, `view_uniform` | `SpritePreparedFrame`, `SpriteInstanceBuffer`, UUID-ordered `SpriteAtlasIndex`, `SpriteNormalIndex`, atlas textures, `SpriteInstance`, `SpriteViewBuffer` |
| `pipeline`, `render_resources` | Sprite shaders and pipelines (`src/shaders/`), AOT variant sets in `pipeline::shader_variants`; `SpriteRenderResources` (nearest/linear samplers, `(GpuTextureId, FilterMode)` bind-group caches, `render_resources::pipelines`) |
| `camera_jobs` | The `Camera2D` kind cameras (one job per camera) and output preparation |
| `plugin`, `render_plugin` | `SpritePlugin`; `RenderPlugin2D`, `SpriteRenderPrepPlugin`, `Camera2DJobsPlugin`, `InterleavedCamera2DPlugin` |
| `light2d_viewport`, `ui_integration` | `LightViewport2D` updates (`lighting-2d`); catalog sprites as UI images by key or id, sharing `TextureStore` or `AssetId`-cached atlas textures (`ui-integration`) |
| `src/script.rs`, `src/engine.rs` | Explicit opt-in script API re-exports; engine-facing asset construction, state accessors, and validated writes |

## Key types

- `AcaciaSpritesFeature` and `AcaciaWorldSpritesFeature`: the painter passes,
  drawing 2D views (`Camera2D` standalone or over a 3D chain's tone-mapped
  image) and a 3D camera's world sprites into `hdr`.
- `SpriteGpuTable` and `GpuSpriteRecord`: persistent 112-byte per-sprite
  GPU table updated incrementally from ECS change readers, removal hooks
  and `acacia_ecs::engine::PreviousPoseReader2D` fixed-step overstep alpha,
  holding current and previous transforms for motion vectors.
- `SpriteGpuCuller`: per-world GPU scratch buffers and compute dispatch
  state (`cs_clear`, `cs_cull`, `KeyedSort`, `cs_pack`, `cs_pack_meta`,
  `cs_build_slices`) producing `sorted_instances` and indirect slice args.
- `CollectedFrame` and `CollectedSprite`: on-demand CPU sprite snapshot
  returned by `collect_sprites` for editor stats, picking and tests.
- `SpriteInstance`: the 48-byte per-instance vertex record (affine rows,
  `unorm16` region and pivot, sRGB colour and fill, flags and atlas).
- `RenderDrawRegistry2D` and `RenderDraw2D`: draws other packages submit into the same pass.
- `RenderCamera2D`: a `Camera2D` with the transform it renders from.

## Flow

1. `PreRender` builds `SpriteRenderResources` for the target format once a
   device exists, uploads the view uniform and atlas textures, updates
   `ParallaxOffset` (base offset and view-filling `ParallaxCopyRange`), and
   incrementally syncs changed sprites into `SpriteGpuTable`.
2. `Camera2DJobsPlugin` (2D-only) or `InterleavedCamera2DPlugin` (among
   `Camera3D` jobs) registers the `Camera2D` cameras with `CameraRenderers`,
   which `acacia_render::render_pipeline_system` renders by priority; output
   preparation updates the view's table without walking unchanged entities.
3. `AcaciaSpritesFeature::build` schedules `sprite_cull` (`sprite_world_cull`
   for 3D views) to cull, sort, pack and slice visible sprites on the GPU,
   then draws the `K + 1` indirect slices interleaved with contributed draws,
   world text and world UI in one pass (falling back to CPU table batches).

## Invariants and decisions

1. One pass paints the 2D scene: contributors extend it rather than
   adding a feature, and an order-preserving sort puts contributed
   draws before sprites when keys tie.
2. `sprite_sort_key` and `sprite_cull.wgsl` share `acacia-render`'s
   `sort_key` ordering (layer, order, `sort_depth`, translucency, atlas,
   entity tie-break); editor picking uses the same key, so the sprite
   drawn on top is the one picked.
3. `SpriteAtlasIndex` assigns each atlas a UUID-ordered index across
   frames and views, and `SpriteNormalIndex` assigns dense normal-map
   slots (slot 0 reserved for the default neutral normal), so persistent
   table slots stay valid as sprites cull in and out of view.
4. Every compute entry point in `sprite_cull.wgsl` binds at most four
   storage buffers per stage, staying within downlevel hardware limits.
5. The first camera on a target clears all of it, so pixels no camera
   covers hold its background rather than the last frame.
6. Display colours go to the frame output and `ldr`; scene-referred
   light goes to `hdr`, which a tone map resolves.
7. Animation overrides the drawn sprite through `EffectiveSpriteRegistry`,
   so this crate never names `acacia-animation2d`'s component.
8. This crate depends on `acacia-light2d`, not the reverse; it writes
   `LightViewport2D` because it owns `Camera2D` and `PixelsPerUnit`.
9. Non-default sprite and world-sprite motion targets queue every variant
   on first demand (`PipelineBatch`), draw nothing until all are ready and
   keep only ready bundles or final failures.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`,
  `acacia-image`, `acacia-zone`, `acacia-ecs`, `acacia-app`,
  `acacia-node`, `acacia-loader`, `acacia-binary`, `acacia-core`;
  optional `acacia-light2d`, `acacia-ui-paint`; `acacia-wgsl-minify` in
  `build.rs`.
- Dependents: `acacia-runtime`, `acacia`, the 2D packages
  (`acacia-animation2d`, `acacia-particles2d`, `acacia-tilemap`,
  `acacia-terrain`, `acacia-tween`) and their `-ffi`, `-editor`, import
  and `-shader-aot` crates, `acacia-build`, `acacia-import-support`.

## Features

- `render` (default): everything beyond the data surface.
- `asset-data`: the data surface alone, for `acacia-build`, importers,
  `acacia-tilemap` and `acacia-terrain`.
- `lighting-2d`: the lit sprite path and `light2d_viewport`.
- `ui-integration`: sprites as UI images through `acacia-ui-paint`.
- `authoring`, `shader-authoring`: node authoring; the shader variant
  sets for `acacia-rendering2d-shader-aot`.

## Testing

- `src/tests/` mirrors the modules, with `src/tests/gpu/` exercising the
  GPU culler, sprite table upload, fallback batching, motion pass, pixel
  snapping and pipeline cache on a live device. `tests/integration/`:
  `pipeline_registration`, `light2d_mrt` (`lighting-2d`), `shader_parse`
  (`shader-authoring`).
- `benches/sprite_prep.rs` (`shader-authoring`) measures sprite frame
  preparation (`render2d-sprite-prep` in `benchmarks.toml`).
- Steps: `breadth.acacia-render2d`, `breadth.acacia-render2d.lighting`,
  `breadth.acacia-render2d.shader`, `breadth.acacia-render2d.ui-integration`,
  `gpu.render2d-resources`; `gpu.runtime-camera2d-jobs` renders every
  `Camera2D` through `acacia-runtime`.

## Entry points

- `SpritePlugin`, `RenderPlugin2D`, `Camera2DJobsPlugin` and
  `InterleavedCamera2DPlugin`, added by `acacia-runtime` for the
  `acacia-rendering2d` package (`RenderPlugin2D` and `InterleavedCamera2DPlugin` register a `CameraRenderers` baseline hook so sprite targets and `world_sprites` reconcile at assembly regardless of plugin order); `register_authored_feature_constructors` (sprite descriptors and `isometric_angle` schema; `acacia-build` calls it too). Sprite prep and 2D camera jobs register `apply_sort_settings` and `cull_2d_entities` on `CameraRenderers`.
- `script`: opt-in script surface re-exporting `Camera2D`, `PixelScalingMode`, `PixelFramingMode`, `PixelSnapMode`, `PixelUpscaleFilter`, `ParallaxLayer`, `ParallaxLayerError`, `PivotMode`, `Sprite`, `SpriteRenderer`, `FLAG_VISIBLE`, `PixelsPerUnit` and `TextureAtlas`.
