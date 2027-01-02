# acacia-render2d

The 2D renderer: `Camera2D`, sprite and atlas assets, `SpriteRenderer`
(simple, 9-slice, tiled, polygon mesh, mask interaction, filter overrides,
and custom `MaterialInstance` shaders), `SortingGroup`, `SpriteMask`, sort
markers, and the painter-ordered pass (`AcaciaSpritesFeature`).

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Owns the 2D data surface (`asset-data`): `Sprite`, `TextureAtlas`,
  `SpriteMesh`, their stored forms and loaders, and `PixelsPerUnit`.
- Owns the 2D components: `Camera2D`, `SpriteRenderer` (`SpriteDrawMode`,
  an optional `FilterMode`, `SpriteMaskInteraction`, `SpriteRendererError`),
  `SortingGroup`, `SpriteMask` (`SpriteMaskError`), `YSort`,
  `IsometricSort`, `ParallaxLayer` (`ParallaxLayerError`), `ParallaxOffset`
  and runtime `ParallaxPhase`, with their node descriptors.
- Maintains a persistent GPU sprite table (`SpriteGpuTable`) from ECS
  changes (9-slice/tiled slots, polygon/masked/custom-material records,
  `SortingGroup` ranks), culls, sorts and packs quads on GPU
  (`sprite_cull.wgsl` + `KeyedSort`), and interleaves slices with
  polygon/masked/custom-material sprites and 8-bit stencil passes; also
  draws 3D-camera world sprites (with motion vectors) and `Camera2D` jobs
  (with `lighting-2d`, into colour/normal targets and `LightViewport2D`).

## Layout

| Module | Responsibility |
|---|---|
| `sprite_asset`, `loader`, `atlas_loader`, `units`, `serde_helpers` | Asset types and loaders; the data surface, with a stand-in atlas texture without pixels when headless |
| `camera2d`, `camera2d_serde`, `camera_selection`, `camera_viewports` | `Camera2D` (`TextureRef` target, `renderer`, virtual resolution, framing, optional per-camera upscale filter and pixel snap overrides resolved via `Render2DSettings` against `PixelPerfectDefaults`, smooth subpixel camera, setters that refuse a bad zoom, viewport or reference resolution), `Camera2DError`, screen/world conversions, `ExclusiveCamera2D`, `Render2DView`, `CameraViewportProviders` (including window main camera) |
| `renderer`, `sprite_renderer_serde`, `sort`, `sort_serde`, `sorting_group`, `sorting_group_serde`, `sprite_mask`, `sprite_mask_serde`, `parallax`, `visibility` | `SpriteRenderer`, `SpriteDrawMode`, `SpriteMaskInteraction`, `SpriteRendererError`, `SortingGroup`, `SpriteMask`, `SpriteMaskError`, sort markers/`sprite_sort_key`, `ParallaxLayer`/`ParallaxOffset`, `VisibilityBitset2D` |
| `sprite_patches`, `polygon_mesh` | 9-slice/`Tiled` (`MAX_TILED_SPRITE_QUADS`) sub-quad decomposition, effective filter/size helpers; `SpriteMesh` validation and `AssetId`-keyed `SpritePolygonMeshCache` |
| `effective_sprite` | `EffectiveSpriteRegistry`, the sprite override hook |
| `render_feature` | `collect_sprites`, `cull_2d_entities`; `feature` (`AcaciaSpritesFeature`, `AcaciaWorldSpritesFeature`), `cull_pass`, `sprite_batch` (indirect slices, polygon/masked/custom-material/mask-op submission, CPU fallback), `contributor` (`RenderDrawRegistry2D`), `motion`, `world_lighting` |
| `gpu_table`, `gpu_cull` | Persistent `SpriteGpuTable` (`GpuSpriteRecord`, `sync`, `slots`, `polygon`, `masked`, `material`, `groups`); `SpriteGpuCuller`, `special_buffers`, slice schedule and bindless/polygon/masked/material draw buffers |
| `frame_prep`, `atlas_index`, `atlas_upload`, `instance`, `view_uniform` | `SpritePreparedFrame`, `SpriteInstanceBuffer`, UUID-ordered `SpriteAtlasIndex`, `SpriteNormalIndex`, atlas textures, `SpriteInstance`, `SpriteViewBuffer` |
| `sprite_material`, `pipeline`, `render_resources` | `SpriteMaterialGpuCache` (`@group(2)` custom `MaterialInstance` shaders, uniforms, textures, MRT/stencil/depth pipelines); sprite shaders (`src/shaders/`), `SPRITE_STENCIL_FORMAT`, `sprite_stencil_depth_state`, AOT variants (`pipeline::shader_variants`), `SpriteRenderResources` (`pipelines`, `stencil_pipelines`) |
| `camera_jobs`, `plugin`, `render_plugin` | `Camera2D` render jobs; `SpritePlugin`, `RenderPlugin2D`, `SpriteRenderPrepPlugin`, `Camera2DJobsPlugin`, `InterleavedCamera2DPlugin` |
| `light2d_viewport`, `ui_integration` | `LightViewport2D` world rect and `pixel_grid` updates (`lighting-2d`); catalog sprites claimed via `UIImageResolveContext::claim` as UI images (`ui-integration`) |
| `src/script.rs`, `src/engine.rs` | Explicit opt-in script API re-exports; engine asset builders, `effective_sprite_size_world`, state accessors and `check_*`/`apply_*` writes |

## Key types

- `AcaciaSpritesFeature` and `AcaciaWorldSpritesFeature`: painter passes.
- `SpriteGpuTable` / `GpuSpriteRecord`: 112-byte quad table plus polygon,
  masked and custom-material records synced from ECS and `PreviousPoseReader2D`.
- `SpriteMaterialGpuCache`: `MaterialPassTag::SPRITE` shader modules,
  `@group(2)` bind groups and MRT/stencil/depth pipelines.
- `SpritePolygonMeshCache`: `AssetId`-keyed GPU vertex/index cache for
  polygon `SpriteMesh` assets, invalidated on `AssetEvent` and swept of
  unused entries so steady-state frames allocate no mesh buffers.
- `SpriteGpuCuller`: GPU compute scratch buffers (`cs_clear`, `cs_cull`,
  `KeyedSort`, `cs_pack`, `cs_pack_meta`, `cs_build_slices`) producing
  `sorted_instances`, indirect slices and reusable special draw buffers.
- `SortingGroup`, `SpriteMask`, `SpriteMaskInteraction`, `SpriteMaskError`,
  `CollectedFrame`, `CollectedSprite`, `SpriteInstance`,
  `RenderDrawRegistry2D`, `RenderDraw2D`, `RenderPassTarget2D`, `RenderCamera2D`.

## Flow

1. `PreRender` builds `SpriteRenderResources`, uploads the view uniform
   and atlas textures (including `SpriteMask` atlases), updates
   `ParallaxOffset`, incrementally syncs `SpriteGpuTable`, updates
   `SpritePolygonMeshCache` and prepares `SpriteMaterialGpuCache`.
2. `Camera2DJobsPlugin` or `InterleavedCamera2DPlugin` registers
   `Camera2D` jobs with `CameraRenderers`; output prep updates the view
   without walking unchanged entities.
3. `AcaciaSpritesFeature` runs `sprite_cull` (`sprite_world_cull` for 3D) to
   cull, sort, pack and slice quads on GPU, publishes a composited `Camera2D`
   layer's view via `RhiRenderGraph::set_layer_2d_view`, attaches cleared
   `SPRITE_STENCIL_FORMAT` when masks are active, and interleaves indirect
   slices with mask ops, special sprites, contributors, world text and UI.

## Invariants and decisions

1. One pass paints the 2D scene: contributors, polygon, masked and
   custom-material sprites and stencil mask ops interleave with quad
   slices in exact 4-word `sort_key` order; at ties, mask `Increment`
   runs before draws and mask `Decrement` runs after.
2. A `World` without a `SortingGroup` takes a fast path with no `Parent`
   walk. Grouped sprites use `w1[7:0] = 0xFE`, `w2 = group_rank`,
   `w3 = intra_rank`, so groups sort atomically across atlases; a
   `RenderDraw2D` with an entity takes the rank of the grouped sprite it
   paints before, and `engine::effective_sort_layer` is the layer it lights on. `engine::sprite_atlas_handle` is the loaded atlas of a sprite.
3. Stencil activates on `Camera2D` views only when an active `SpriteMask`
   or masked draw is visible (detaching interleaved world UI/text so
   depth-stencil states stay compatible); mask `fs_mask` discards below
   `alpha_cutoff` with `IncrementClamp`/`DecrementClamp` ref-counting.
4. `SpriteAtlasIndex` / `SpriteNormalIndex` assign dense UUID-ordered atlas
   (16-bit capped) and normal slots (0 = neutral). `flags_atlas` packs atlas
   index (`8..23`) and `SortLayer` (`24..31`), written unblended into
   single-sampled `@location(1).a` (empty `a=0,rgb=0` discarded); custom
   shaders draw through their `LitSpriteCoverage` entry, and one without it
   (own varyings) masks `@location(1)` and keeps the layer beneath it.
5. `sprite_cull.wgsl` binds at most four storage buffers per stage.
6. `SpriteGpuTable` tracks the `FilterMode` of each slot, the atlas's where its renderer names none; non-bindless mixed
   filters fall back to per-batch samplers.
7. Polygon `SpriteMesh` flips mirror signed scale and pivot around the anchor
   with one cached mesh buffer per `AssetId`.
8. First camera clears its target; display targets hold encoded colour while
   `hdr` holds scene-referred light.
9. Animation overrides sprites via `EffectiveSpriteRegistry`; this crate
   depends on `acacia-light2d`, never the reverse.
10. Non-default pipelines queue via `PipelineBatch` and cache ready/failed
    entries only.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`,
  `acacia-image`, `acacia-zone`, `acacia-ecs`, `acacia-app`, `acacia-node`,
  `acacia-loader`, `acacia-binary`, `acacia-core`; optional `acacia-light2d`,
  `acacia-ui-paint`; `acacia-wgsl-minify` in `build.rs`.
- Dependents: `acacia-runtime`, `acacia`, 2D packages (`acacia-animation2d`,
  `acacia-particles2d`, `acacia-tilemap`, `acacia-terrain2d`, `acacia-tween`)
  and their `-ffi`/`-editor`/import/`-shader-aot` crates, `acacia-build`,
  `acacia-import-support`.

## Features

- `render` (default): full 2D renderer beyond the data surface.
- `asset-data`: data surface alone for build, import, tilemap, terrain.
- `lighting-2d`: lit MRT/forward sprite paths and `light2d_viewport`.
- `ui-integration`: sprites as UI images via `acacia-ui-paint`.
- `authoring`, `shader-authoring`: node authoring and AOT shader sets.

## Testing

- `src/tests/` mirrors modules (`sorting_group`, `sprite_mask`,
  `sprite_patches`, `polygon_mesh`) and `src/tests/gpu/` (stencil, sorting
  groups, materials, GPU culler, table upload, filters, 9-slice/tiled/polygon,
  fallback, motion, pixel snap, pipeline cache); `tests/integration/`:
  `pipeline_registration`, `light2d_mrt` (`lighting-2d`), `shader_parse`.
- `benches/sprite_prep.rs` (`shader-authoring`, `render2d-sprite-prep`).
- Steps: `breadth.acacia-render2d`, `breadth.acacia-render2d.lighting`,
  `breadth.acacia-render2d.shader`, `breadth.acacia-render2d.ui-integration`,
  `gpu.render2d-resources`, `gpu.runtime-camera2d-jobs`.

## Entry points

- `SpritePlugin`, `RenderPlugin2D`, `Camera2DJobsPlugin`,
  `InterleavedCamera2DPlugin` (`acacia-runtime`); `cull_2d_entities`,
  `register_authored_feature_constructors`, `apply_sort_settings`.
- `script`: re-exports `Camera2D`, `PixelScalingMode`, `PixelFramingMode`,
  `PixelSnapMode`, `PixelUpscaleFilter`, `ParallaxLayer`,
  `ParallaxLayerError`, `PivotMode`, `SortingGroup`, `Sprite`,
  `SpriteDrawMode`, `SpriteMask`, `SpriteMaskError`,
  `SpriteMaskInteraction`, `SpriteRenderer`, `SpriteRendererError`,
  `PixelsPerUnit`, `TextureAtlas`.
