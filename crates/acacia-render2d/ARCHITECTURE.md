# acacia-render2d

The 2D renderer: `Camera2D`, sprite and atlas assets, the
`SpriteRenderer` component and its sort markers, and the one
painter-ordered pass (`SpritesFeature`) that draws sprites and the 2D
draws other packages contribute.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Owns the 2D data surface, usable without a GPU (`asset-data`):
  `Sprite`, `TextureAtlas`, `SpriteMesh`, their stored forms and loaders,
  and `PixelsPerUnit`.
- Owns the 2D components: `Camera2D`, `SpriteRenderer`, `YSort`,
  `IsometricSort`, `ParallaxLayer`, `ParallaxOffset`, with their node
  descriptors.
- Collects, culls, sorts and packs sprites each frame, uploads atlases
  and instances, and draws them in `acacia::sprites`
  (`SPRITES_FEATURE_ID`).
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
| `sprite_asset`, `loader`, `atlas_loader`, `units`, `serde_helpers` | Asset types and loaders; the data surface |
| `camera2d`, `camera2d_serde`, `camera_selection`, `camera_viewports` | `Camera2D`, screen and world conversions, `ExclusiveCamera2D`, `Render2DView` |
| `renderer`, `sprite_renderer_serde`, `sort`, `sort_serde`, `parallax`, `visibility` | `SpriteRenderer`, sort markers and `sprite_sort_key`, parallax, `VisibilityBitset2D` |
| `effective_sprite` | `EffectiveSpriteRegistry`, the sprite override hook |
| `render_feature` | `collect_sprites`, `SpritesFeature`, `RenderDrawRegistry2D`, world-sprite motion and lighting |
| `frame_prep`, `atlas_index`, `atlas_upload`, `instance`, `view_uniform` | `SpritePreparedFrame`, `SpriteInstanceBuffer`, UUID-ordered `SpriteAtlasIndex`, atlas textures, `SpriteInstance`, `SpriteViewBuffer` |
| `pipeline`, `render_resources` | Sprite shaders and pipelines (`src/shaders/`), `SpriteRenderResources` |
| `camera_jobs` | `render2d_pipeline_system`, Camera2D jobs and output preparation |
| `plugin`, `render_plugin` | `SpritePlugin`; `RenderPlugin2D`, `SpriteRenderPrepPlugin`, `InterleavedCamera2DPlugin` |
| `light2d_viewport`, `ui_integration` | `LightViewport2D` updates (`lighting-2d`); sprites as UI images (`ui-integration`) |

## Key types

- `SpritesFeature`: the painter pass, drawing every view, a `Camera2D`
  layer over a 3D chain's tone-mapped image, or a 3D camera's world
  sprites into `hdr`.
- `CollectedFrame` and `CollectedSprite`: one frame's culled, sorted
  sprites with per-frame atlas indices.
- `SpriteInstance`: the 48-byte per-instance vertex record (affine rows,
  `unorm16` region and pivot, sRGB colour and fill, flags and atlas).
- `RenderDrawRegistry2D` and `RenderDraw2D`: draws other packages, such
  as tilemaps, submit into the same pass.
- `RenderCamera2D`: a `Camera2D` with the transform it renders from.

## Flow

1. `PreRender` builds `SpriteRenderResources` for the target format
   once a device exists, uploads the view uniform and atlas textures,
   and runs `collect_sprites` for the active camera, uploading the
   instances.
2. `render2d_pipeline_system` renders each active `Camera2D` as its own
   job, lowest priority first; output preparation collects again unless
   the frame was last prepared for the same view.
3. `SpritesFeature::build` merges sprite batches and contributed draws
   in sort order and draws them in one pass.

## Invariants and decisions

1. One pass paints the 2D scene: contributors extend it rather than
   adding a feature, and an order-preserving sort puts contributed
   draws before sprites when keys tie.
2. `sprite_sort_key` orders by sort layer, order, `sort_depth`,
   translucency, then atlas; editor picking uses the same key, so the
   sprite drawn on top is the one picked.
3. `SpriteAtlasIndex` assigns each atlas a UUID-ordered index across frames
   and views, so an identical scene sorts identically across runs and
   culling leaves atlas indices unchanged.
4. The first camera on a target clears all of it, so pixels no camera
   covers hold its background rather than the last frame.
5. Display colours go to the frame output and `ldr`; scene-referred
   light goes to `hdr`, which a tone map resolves.
6. Animation overrides the drawn sprite through `EffectiveSpriteRegistry`,
   so this crate never names `acacia-animation2d`'s component.
7. This crate depends on `acacia-light2d`, not the reverse; it writes
   `LightViewport2D` because it owns `Camera2D` and `PixelsPerUnit`.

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

- `src/tests/` mirrors the modules. `tests/integration/`:
  `pipeline_registration`, `light2d_mrt` (`lighting-2d`), `shader_parse`
  (`shader-authoring`).
- Steps: `breadth.acacia-render2d`, `breadth.acacia-render2d.lighting`,
  `breadth.acacia-render2d.shader`; `gpu.runtime-camera2d-jobs` renders
  every `Camera2D` through `acacia-runtime`.

## Entry points

- `SpritePlugin`, `RenderPlugin2D` and `InterleavedCamera2DPlugin`, added
  by `acacia-runtime` for the `acacia-rendering2d` package.
- `register_authored_feature_constructors` and `render2d_pipeline_system`.
