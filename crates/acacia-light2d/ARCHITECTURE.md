# acacia-light2d

Optional 2D lighting: point, spot, directional and ambient lights, polygon
shadow casters, the per-output light upload, the compute pass that builds
a 1D shadow map per shadowed light, and the fullscreen pass that lights
the sprites `acacia-render2d` draws.

Package: `acacia-lighting2d`. Zone: runtime.

## Responsibilities

- Owns `PointLight2D`, `SpotLight2D`, `DirectionalLight2D`, `AmbientLight`
  and `ShadowCaster` (including `falloff_bands`, `dither`, `casts_shadows`,
  `shadow_strength`, `shadow_softness`, `target_sort_layers`, the point/spot
  `cookie`, and spot `inner_angle`/`outer_angle`) with their node descriptors.
- Owns the resources `LightActive2D`, `LightViewport2D`,
  `GeneratedShadowOccluders2D`, `ShadowPreparedFrame`, `LightBuffer2D` and
  `ShadowMap2D`.
- Collects shadow-caster edges once per frame and gives each shadowed
  point or spot light a slot and edge range (`prepare_shadow_frame`).
- Uploads the lights an output sees (`prepare_lights_2d`).
- Draws the shadow map (`AcaciaShadowRenderFeature2D`) and the lighting
  composite (`AcaciaLightRenderFeature2D`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `LightPlugin2D`, `add_light_2d_render_features` |
| `components`, `viewport` | The light and caster components (private fields with accessors); `LightActive2D`, `LightViewport2D` |
| `engine`, `error` | The `check_set_*` / `apply_set_*` pair of each light field and `ShadowCaster` shape; `Light2DError`, one variant per rule |
| `node_descriptors` | Node descriptors; colour, direction, `TargetSortLayersField` and cookie key groups (`src/node_descriptors/lights.rs`) and the caster's shape key |
| `light_buffer`, `frame_prep` | `GpuLight2D`, `LightBuffer2D`; `prepare_lights_2d` and point-light culling |
| `shadow`, `shadow_pass` | `prepare_shadow_frame`, `GeneratedShadowOccluders2D` and `ShadowPreparedFrame`; the `shadow2d` compute pass, `ShadowMap2D` |
| `render_feature` | `AcaciaLightRenderFeature2D`; its pipeline cache (`src/render_feature/resources.rs`) |
| `shader_package`, `shader_registry` | Baked shader lookup; `VARIANT_SETS`, with `shader-authoring` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `LightPlugin2D`: registers components and descriptors, inserts resources,
  schedules `prepare_shadow_frame` in `PreRender` after
  `PropagateTransforms`, initializes GPU resources when `GpuDevice`
  exists, adds the light pass to `AcaciaRenderer` and
  `CameraSourceKind::Camera2D`, and reconciles its target at assembly.
- `LightViewport2D`: camera world rect, normalized viewport, active pixel
  rect, and `pixel_grid` (`[origin_x, origin_y, snap_step, dither_step]`),
  for local-light culling, world-position rebuild, and 4x4 dithering.
- `GpuLight2D`: 112-byte light record; `spot_angles` holds falloff, shadow
  slot, `falloff_bands`, and `dither`; `shadow_cone` holds
  `shadow_strength`, `shadow_softness`, `cos(inner_angle)`, and
  `cos(outer_angle)`; `target_layers_lo`/`target_layers_hi` carry the
  256-bit `SortLayer` mask (all ones when `target_sort_layers` is empty).
- `AcaciaLightRenderFeature2D` (`acacia::light2d`): reads `sprite_color`,
  `sprite_normal` (`.xyz` view normal falling back to `(0, 0, 1)` on zero
  length; `.a` integer `SortLayer` via `textureLoad` without filtering),
  and `shadow_map_2d`, uploads the 48-byte `LightViewUniform`, and writes
  its target, `ldr` when the pipeline has `acacia::composite` or
  `acacia::tonemap`, else the frame output (lighting into `light2d_virtual`
  and upscaling via `acacia-render`'s filter pass when virtual extents or
  `source_uv` apply).
- `AcaciaShadowRenderFeature2D` (`acacia::light2d::shadow`): writes
  `SHADOW_MAP_2D_NAME`, an `R32Float` texture of `SHADOW_ANGLE_SAMPLES`
  angles by `SHADOW_LIGHT_SLOTS` lights holding the nearest occluder
  distance.

## Flow

1. `PreRender`, after `PropagateTransforms`: `prepare_shadow_frame` turns
   every caster into world edges and assigns shadow slots from this frame's
   `WorldTransform2D`.
2. Per output, `acacia-render2d` writes `LightViewport2D` and calls
   `prepare_lights_2d`, which uploads ambient, directional and visible
   point and spot lights (aimed along `WorldTransform2D::right()`) into
   `LightBuffer2D`.
3. The sprite feature builds `AcaciaShadowRenderFeature2D` when it draws lit
   sprites; a lit `Camera2D` layer draws colour and normals.
4. The `light2d` pass lights the sprites into the target, over the
   camera's background when the camera clears.

## Invariants and decisions

1. Lighting is opt-in: nothing changes until a game or package adds
   `LightPlugin2D`. `LightActive2D` tells `acacia-render2d` to draw
   normals, and the light pass adds nothing to a graph without
   `sprite_color` and `sprite_normal`.
2. This crate does not depend on `acacia-render2d`: it owns
   `LightViewport2D` and seeds its default, and `acacia-render2d`, which
   owns `Camera2D`, writes it.
3. A point or spot light uploads only if its radius circle meets the
   viewport, so an off-screen light's shadow is culled with it. Without a
   viewport (a 3D camera's world sprites) every local light uploads.
4. At most `MAX_LIGHTS_2D` lights upload per output. At most
   `SHADOW_LIGHT_SOFT_CAP` shadow-casting (`casts_shadows = true`) point
   and spot lights share the slots, sorted by `(entity.index(), kind)`
   among lights whose bounds touch an edge; the edge list stops at
   `MAX_SHADOW_EDGES_2D`. Non-casting and overflow lights upload slot -1.
5. Shaders come from the baked `ShaderVariantCache`. A missing package,
   resource or device makes a pass warn and skip, never panic.
6. Descriptor keys stay in the `acacia.render2d.*` namespace, since
   authored node files carry them.
7. Each checked field's rule has one copy, its `check_set_*` in `engine`,
   whose value `apply_set_*` writes. Its `set_*` and `with_*` on each light
   and caster run the pair and return `Light2DError`; the C ABI and Rust
   scripts write through them. A refused write changes nothing. A light
   read from a file meets no rule. Nothing in `engine` adds a component.
   A `cookie` has no check; only an asset one is saved; no pass reads it.
8. Light colors are encoded in sRGB: `color()` and `set_color` move the
   channels of a `Color` as they are and leave its alpha out, and
   `prepare_lights_2d` decodes them to the linear light the shaders sum.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`,
  `acacia-ecs`, `acacia-app`, `acacia-node`, `acacia-api-desc`,
  `acacia-binary`, `acacia-core`, `thiserror`; `acacia-wgsl-minify` in
  `build.rs`.
- Dependents: `acacia-render2d` (`lighting-2d`), `acacia-tilemap`
  (`lighting-2d`), `acacia-runtime`, `acacia-light2d-ffi`,
  `acacia-light2d-shader-aot`, `acacia-rendering3d-shader-aot`,
  `acacia-terrain2d-shader-aot`, `acacia-editor-manifest`,
  `acacia-light2d-editor`, `acacia-build`, `acacia`.

## Features

- `authoring`: node authoring in `acacia-api-desc`, `acacia-binary`, `acacia-node`.
- `shader-authoring`: `shader_registry`, for `acacia-light2d-shader-aot`.

## Testing

- `src/tests/` mirrors the modules; `engine` holds the rule of each
  checked setter. `tests/integration/`: `plugin` (registration, round
  trips, `PreRender` shadow order, GPU bootstrap) and `shader_compile`
  (`shader-authoring`).
- Bench: `light2d_frame_prep` (`light2d-frame-prep` in `benchmarks.toml`)
  counts the shadow frame. `light2d_pass_costs` in
  `acacia-render-integration` times the passes.
- Steps: `breadth.acacia-light2d` (GPU adapter),
  `breadth.acacia-light2d.shader`, `gpu.light2d-plugin`,
  `gpu.light-draw-resources`.

## Entry points

- `LightPlugin2D`, added by `acacia-runtime` for the `acacia-lighting2d`
  package and by `acacia-editor-manifest`.
- `add_light_2d_render_features`, registered on `CameraSourceKind::Camera2D`
  by `LightPlugin2D` and also called by `acacia-render2d`'s
  `InterleavedCamera2DPlugin`.
- `prepare_lights_2d`, called by `acacia-render2d` per output.
- `script`: opt-in script surface re-exporting 2D light and shadow caster components.
