# acacia-render2d

The 2D renderer: `Camera2D`, sprite and atlas assets, `SpriteRenderer`
(simple, 9-slice, tiled, polygon mesh, and per-renderer filter overrides),
sort markers, and the painter-ordered pass (`AcaciaSpritesFeature`).

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Owns the 2D data surface (`asset-data`): `Sprite`, `TextureAtlas`,
  `SpriteMesh`, their stored forms and loaders, and `PixelsPerUnit`.
- Owns the 2D components: `Camera2D`, `SpriteRenderer` (`SpriteDrawMode`,
  `SpriteFilterMode`, `SpriteRendererError`), `YSort`, `IsometricSort`,
  `ParallaxLayer` (`ParallaxLayerError`), `ParallaxOffset` and runtime
  `ParallaxPhase`, with their node descriptors.
- Maintains a persistent GPU sprite table (`SpriteGpuTable`) from ECS
  changes (including 9-slice/tiled patch slots and persistent polygon
  mesh records), culls, sorts and packs quad sprites on the GPU
  (`sprite_cull.wgsl` + `KeyedSort`), and draws them via indirect slices
  interleaved with cached polygon `SpriteMesh` draws in `acacia::sprites`.
- Draws world sprites seen by a 3D camera in `acacia::world_sprites`,
  with their motion vectors (`world_sprite_motion`).
- Renders one job per active `Camera2D`, alone or among `Camera3D` jobs.
- With `lighting-2d`, draws lit sprites into colour and normal targets
  for `acacia-light2d` and feeds it the camera's world viewport and
  art-pixel grid (`LightViewport2D::pixel_grid`).

## Layout

| Module | Responsibility |
|---|---|
| `sprite_asset`, `loader`, `atlas_loader`, `units`, `serde_helpers` | Asset types and loaders; the data surface, with a stand-in that loads an atlas's texture without pixels in a world without presentation |
| `camera2d`, `camera2d_serde`, `camera_selection`, `camera_viewports` | `Camera2D` (virtual resolution, framing, upscale filter, smooth subpixel camera with capture-cropped visible projections, and pixel snapping), screen and world conversions, `ExclusiveCamera2D`, `Render2DView`, framed `CameraViewportProviders` |
| `renderer`, `sprite_renderer_serde`, `sort`, `sort_serde`, `parallax`, `visibility` | `SpriteRenderer`, `SpriteDrawMode`, `SpriteFilterMode`, `SpriteRendererError`, sort markers and `sprite_sort_key`, `ParallaxLayer` repeat/autoscroll and `ParallaxOffset`, `VisibilityBitset2D` |
| `sprite_patches`, `polygon_mesh` | 9-slice and `Tiled` (`MAX_TILED_SPRITE_QUADS`) sub-quad decomposition, effective filter/size helpers; `SpriteMesh` validation, vertex conversion and `AssetId`-keyed `SpritePolygonMeshCache` |
| `effective_sprite` | `EffectiveSpriteRegistry`, the sprite override hook |
| `render_feature` | `collect_sprites`, `cull_2d_entities`; `feature` (`AcaciaSpritesFeature`, `AcaciaWorldSpritesFeature`), `cull_pass`, `sprite_batch` (indirect slices, polygon submission, CPU fallback), `contributor` (`RenderDrawRegistry2D`), `motion`, `world_lighting` |
| `gpu_table`, `gpu_cull` | Persistent `SpriteGpuTable` (`GpuSpriteRecord`, `sync`, `slots`, `polygon`) with incremental ECS sync, retained extra slots and polygon records; `SpriteGpuCuller`, slice schedule and bindless/polygon draw buffers |
| `frame_prep`, `atlas_index`, `atlas_upload`, `instance`, `view_uniform` | `SpritePreparedFrame`, `SpriteInstanceBuffer`, UUID-ordered `SpriteAtlasIndex`, `SpriteNormalIndex`, atlas textures, `SpriteInstance`, `SpriteViewBuffer` |
| `pipeline`, `render_resources` | Sprite shaders (`src/shaders/`), AOT variants (`pipeline::shader_variants`), `SpriteRenderResources` (nearest/linear samplers, bind-group caches, `pipelines`) |
| `camera_jobs`, `plugin`, `render_plugin` | `Camera2D` render jobs; `SpritePlugin`, `RenderPlugin2D`, `SpriteRenderPrepPlugin`, `Camera2DJobsPlugin`, `InterleavedCamera2DPlugin` |
| `light2d_viewport`, `ui_integration` | `LightViewport2D` world rect and `pixel_grid` updates (`lighting-2d`); catalog sprites as UI images (`ui-integration`) |
| `src/script.rs`, `src/engine.rs` | Explicit opt-in script API re-exports; engine asset builders, `effective_sprite_size_world`, state accessors and `check_*`/`apply_*` writes |

## Key types

- `AcaciaSpritesFeature` and `AcaciaWorldSpritesFeature`: painter passes
  for 2D views and 3D-camera world sprites.
- `SpriteGpuTable` and `GpuSpriteRecord`: persistent 112-byte quad table
  plus persistent polygon sprite records updated incrementally from ECS
  changes, removal hooks and `PreviousPoseReader2D` interpolation.
- `SpritePolygonMeshCache`: `AssetId`-keyed GPU vertex/index cache for
  polygon `SpriteMesh` assets, invalidated on `AssetEvent` and swept of
  unused entries so steady-state frames allocate no mesh buffers.
- `SpriteGpuCuller`: GPU compute scratch buffers (`cs_clear`, `cs_cull`,
  `KeyedSort`, `cs_pack`, `cs_pack_meta`, `cs_build_slices`) producing
  `sorted_instances`, indirect slice args and reusable polygon instances.
- `CollectedFrame` and `CollectedSprite`: on-demand CPU snapshot from
  `collect_sprites` for editor stats, picking and tests.
- `SpriteInstance`: 48-byte per-instance vertex record.
- `RenderDrawRegistry2D`, `RenderDraw2D`, `RenderCamera2D`.

## Flow

1. `PreRender` builds `SpriteRenderResources`, uploads the view uniform
   and atlas textures, updates `ParallaxOffset`, incrementally syncs
   changed sprites into `SpriteGpuTable` and updates `SpritePolygonMeshCache`.
2. `Camera2DJobsPlugin` or `InterleavedCamera2DPlugin` registers
   `Camera2D` jobs with `CameraRenderers`; output prep updates the view
   without walking unchanged entities.
3. `AcaciaSpritesFeature` schedules `sprite_cull` (`sprite_world_cull`
   for 3D views) to cull, sort, pack and slice quad sprites on the GPU,
   then interleaves indirect slices with polygon sprites, contributors,
   world text and world UI in one pass (falling back to CPU batches).

## Invariants and decisions

1. One pass paints the 2D scene: contributors and polygon sprites
   interleave with quad slices in exact `sort_key` order; tied
   contributors and polygon sprites draw before tied quad slices.
2. `sprite_sort_key`, `sprite_cull.wgsl` and polygon sorting share
   `acacia-render`'s `sort_key` ordering (layer, order, `sort_depth`,
   translucent, atlas, entity tie-break).
3. `SpriteAtlasIndex` assigns UUID-ordered atlas indices and
   `SpriteNormalIndex` assigns dense normal slots (slot 0 = default
   neutral normal), keeping persistent table slots valid across culls.
4. Every compute entry point in `sprite_cull.wgsl` binds at most four
   storage buffers per stage (downlevel hardware limit).
5. `SpriteGpuTable` tracks per-slot `SpriteFilterMode` overrides (skipping
   count map updates when a slot's visibility, layer mask, atlas and
   effective filter do not change); non-bindless views with mixed filter
   modes fall back to per-batch sampler binding.
6. Polygon `SpriteMesh` flips mirror signed scale and pivot around the
   entity anchor so silhouette and UVs mirror together with one cached
   mesh buffer per `AssetId`.
7. First camera on a target clears all of it; display targets hold
   encoded colour while `hdr` holds scene-referred light.
8. Animation overrides sprites via `EffectiveSpriteRegistry`; this crate
   depends on `acacia-light2d`, never the reverse.
9. Non-default pipelines queue variants via `PipelineBatch` and cache
   only ready bundles or final failures.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`,
  `acacia-image`, `acacia-zone`, `acacia-ecs`, `acacia-app`,
  `acacia-node`, `acacia-loader`, `acacia-binary`, `acacia-core`;
  optional `acacia-light2d`, `acacia-ui-paint`; `acacia-wgsl-minify` in
  `build.rs`.
- Dependents: `acacia-runtime`, `acacia`, 2D packages (`acacia-animation2d`,
  `acacia-particles2d`, `acacia-tilemap`, `acacia-terrain`, `acacia-tween`)
  and their `-ffi`, `-editor`, import and `-shader-aot` crates,
  `acacia-build`, `acacia-import-support`.

## Features

- `render` (default): full 2D renderer beyond the data surface.
- `asset-data`: data surface alone for build, import, tilemap, terrain.
- `lighting-2d`: lit MRT/forward sprite paths and `light2d_viewport`.
- `ui-integration`: sprites as UI images via `acacia-ui-paint`.
- `authoring`, `shader-authoring`: node authoring and AOT shader sets.

## Testing

- `src/tests/` mirrors the modules, including `sprite_patches`,
  `polygon_mesh` and `src/tests/gpu/` (GPU culler, table upload, filter
  overrides, 9-slice, tiled, polygon mesh, fallback batching, motion,
  pixel snapping, pipeline cache). `tests/integration/`:
  `pipeline_registration`, `light2d_mrt` (`lighting-2d`), `shader_parse`
  (`shader-authoring`).
- `benches/sprite_prep.rs` (`shader-authoring`, `render2d-sprite-prep`).
- Steps: `breadth.acacia-render2d`, `breadth.acacia-render2d.lighting`,
  `breadth.acacia-render2d.shader`, `breadth.acacia-render2d.ui-integration`,
  `gpu.render2d-resources`, `gpu.runtime-camera2d-jobs`.

## Entry points

- `SpritePlugin`, `RenderPlugin2D`, `Camera2DJobsPlugin` and
  `InterleavedCamera2DPlugin`, added by `acacia-runtime` for the
  `acacia-rendering2d` package (`CameraRenderers` baseline hooks reconcile sprite targets and `world_sprites` at assembly); `register_authored_feature_constructors`; `apply_sort_settings` and `cull_2d_entities` on `CameraRenderers`.
- `script`: re-exports `Camera2D`, `PixelScalingMode`, `PixelFramingMode`,
  `PixelSnapMode`, `PixelUpscaleFilter`, `ParallaxLayer`,
  `ParallaxLayerError`, `PivotMode`, `Sprite`, `SpriteDrawMode`,
  `SpriteFilterMode`, `SpriteRenderer`, `SpriteRendererError`,
  `FLAG_VISIBLE`, `PixelsPerUnit`, `TextureAtlas`.
