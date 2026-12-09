# acacia-material

The 3D scene renderer above the mesh layer: material types and their
loaders, draw collection and routing, the lighting, shadow, sky and
reflection passes, and the `Render` system that draws every 3D camera.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns the `Material` trait, the four built-in kinds (`UnlitMaterial`,
  `LitMaterial`, `PbrMaterial`, `StylizedMaterial`), project-authored
  materials (`AuthoredMaterialAsset`) and diffusion profiles, with their
  loaders, GPU signatures, bind groups and pipelines.
- Turns renderers into per-pass `DrawLists` each frame and registers the
  3D render features: shadows, light clusters, G-buffer and deferred
  lighting, forward, transmissive and transparent passes, sky, reflection
  probes, decals, contact shadows, subsurface diffusion and object motion.
- Builds no meshes, cameras or culling (`acacia-render3d`), no light
  components (`acacia-light3d`) and no post effects (`acacia-post`); it
  adds their features to the pipeline in its order. Holds no C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `plugin`, `lit_plugin`, `pbr_plugin`, `advanced_plugin` | `UnlitPlugin`, `LitPlugin`, `PbrPlugin` and the opt-in `AdvancedRenderingPlugin` (`AdvancedRenderingConfig`) |
| `material`, `loader`, `unlit`, `lit`, `pbr`, `stylized` | `Material`, `MaterialStore`, `MaterialPassInfo` routing, `MaterialGpuSignature`; each kind's uniforms, pipeline resources and `.acaciadata` loader |
| `project_material` | Authored materials over `MaterialShader` and `MaterialInstance`: stores, runtime overrides, GPU bind groups and pipelines |
| `draw`, `sort_key` | `DrawCommand`, `DrawLists`, material and model bind-group stores; the 64-bit `SortKey` |
| `systems` | PreRender systems (material sync, camera uniforms, draw collection, static instance draws) and `render3d_pipeline_system` with its frame plan and probe-face capture |
| `features`, `pbr_features` | `OpaqueUnlitFeature` (unlit, lit, stylized and authored opaque draws), `TransparentFeature`; `GBufferFeature`, `DeferredLightingFeature`, the depth-normal prepass, forward opaque and transmissive PBR |
| `gpu_driven_unlit`, `gpu_driven_lit`, `bindless`, `instance_gpu_buffer` | GPU-culled multi-draw batches, the bindless texture array, the GPU mirror of `InstanceBuffer` |
| `light_buffer`, `light_clusters`, `lighting_group`, `shadow_feature` | `LightBuffer3D` and `GpuLight3D`, clustered light lists, bind group 1 of every lit pass, shadow maps and casters |
| `sky_feature`, `skybox_load`, `reflections`, `baked_indirect` | Sky pass, cubemap sky, baked and realtime reflection probes, lightmaps and probe volumes |
| `decal_feature`, `contact_shadows`, `subsurface`, `diffusion_profile`, `scene_color`, `object_motion` | Screen-space and per-surface effects; the scene-color pyramid the transmissive pass samples; motion vectors |
| `camera_uniforms`, `binding_layouts`, `vertex_media`, `gpu_init`, `retarget`, `warmup` | Camera uniforms, shared layouts, `init_gpu_pipeline_resources`, pipelines that follow the target settings, `warm_scene` |
| `shader_registry`, `shader_package`, `authored_features`, `zone_overrides` | WGSL variant sets; baked package lookup; authored feature constructors; the contact-shadow zone override |

## Key types

- `Material` and `MaterialStore`: type-erased materials by `MaterialId`;
  `MaterialPassInfo` and `MaterialPassMask` say which passes draw one.
- `DrawLists` and `DrawCommand`: one frame's draws per pass bucket,
  ordered by `SortKey` (layer, order, pass value, entity index).
- `AuthoredMaterialStore`, `AuthoredMaterialGpuStore`: authored material
  assets and their prepared GPU state.

## Flow

1. PreRender, in set order: `RetargetMaterialPipelines`,
   `PrepareCameraUniforms` (after `FrustumCull` and `PrepareZones`),
   `InvalidateMeshGpuCache`, `SyncMaterialAssets`, `SyncDiffusionProfiles`,
   `PrepareAuthoredMaterials`, `CollectDrawLists`, then
   `PrepareInstanceBuffer`, `PrepareShadows` and `PrepareLights`.
   Exclusive systems build the GPU-driven batches, size the scene-color
   pyramid and prepare reflections, baked indirect light and the sky.
2. Render: `render3d_pipeline_system` hands `acacia-render` a frame plan:
   one output per `Camera3D` job, the jobs `InterleavedCameraJobs` adds,
   or one default output, plus the realtime reflection captures; the
   views go to `FrameRenderViews`. Each output runs its
   `RenderOutputPreparers` (camera uniforms, shadow output, object
   motion, SSR) and draws the registered features.
3. Frame end: `acacia-post` reads back luminance and adapts exposure.

## Invariants and decisions

1. Plugin order is `UnlitPlugin`, `LitPlugin`, `PbrPlugin`. The first
   holds the stores, loaders and the feature list; `PbrPlugin` inserts
   `ReflectionProbesFeature` before `acacia::light_clusters`, and the lit
   batch producer runs after the unlit one.
2. `MaterialPassInfo::for_builtin_with_lobes` is the one routing table.
   Opaque PBR goes to the G-buffer unless it has lobes the slab cannot
   hold (`MATERIAL_SLAB_LOBE_FLAGS`), then forward opaque; transmission
   goes to the transmissive pass, keeping depth and shadows, because
   transmission is not blending.
3. GPU layouts are mirrored by hand: `MATERIAL_FLAG_*` match
   `shaders/pbr/gbuffer.wgsl`; `GpuLight3D` matches
   `shaders/light/types.wgsl` and `shaders/public/render/lighting.wgsl`;
   `CameraUniforms` matches its WGSL struct. Change both sides together.
4. Pipelines come from baked packages in the `ShaderVariantCache`
   library; `UnlitPlugin` panics when a package is rejected. WGSL sources
   compile in only with `shader-authoring`, from the minified copies
   `build.rs` mirrors out of `shaders/`, through one `compose` path.
5. Without a complete GPU context `UnlitPlugin` inserts only `DrawLists`
   and the GPU systems return early, so the plugins run headless.
6. GPU-driven batching (`GpuDrivenUnlitConfig`, `GpuDrivenLitConfig`, on
   by default) publishes state only for an eligible frame; otherwise the
   per-entity path draws. The lit producer yields when the unlit one
   claimed the cull buffers, so both never build them.
7. Missing lighting inputs bind placeholders that change nothing: zeroed
   shadow uniforms, zero sky irradiance, an occlusion of 1.
8. `retarget_material_pipelines` rebuilds pipelines built for other
   formats or sample counts before anything binds them this frame.
9. `shader-authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`). The crate forbids `unsafe`.
10. A mesh crossfading between LOD levels (`LodCrossfade` non-zero) with
    a lit, stylized or PBR material draws its current level with the
    factor and, once loaded, its next coarser level with the negated
    factor; `lod_dither_discard` keeps complementary pixels for the two.
    Only the current level casts shadows. Unlit and authored materials,
    deformed vertices, skinned, billboard and static draws draw one level.
11. Each frame draw reads its own `InstanceBuffer` row
    (`DrawCommand::instance_range`), so one entity's draws carry different
    factors. `DrawLists` numbers the rows in the buffer's order: draws
    that dither nothing, then authored draws, then crossfading draws.

## Dependencies

- `acacia-render3d` (meshes, cameras, visibility, instances, skinning),
  `acacia-light3d` (lights, shadow config, baked lighting data),
  `acacia-post` with `post3d` (tonemap, composite, TAA, exposure, SSR),
  `acacia-render` with `immediate`, `acacia-mesh`, `acacia-gpu`,
  `acacia-rhi`, `acacia-shader`, `acacia-image`, `acacia-loader`,
  `acacia-zone`, `acacia-node`, `acacia-ecs`, `acacia-app`, `acacia-core`,
  `acacia-binary`, `acacia-value`; `acacia-wgsl-minify` to build.
- `dependency_contract` keeps it out of `acacia-zone` and
  `acacia-zone-editor`.
- Dependents: `acacia-runtime`, `acacia`, `acacia-rendering3d-ffi`,
  `acacia-rendering3d-editor`, `acacia-rendering-editor`,
  `acacia-world-hydrate`, `acacia-lightbake`, `acacia-line`,
  `acacia-environment`, `acacia-terrain`, `acacia-water`, `acacia-tween`,
  `acacia-build`, `acacia-editor-manifest`, `acacia-acceptance`, and the
  rendering3d, vfx and tilemap `-shader-aot` crates.

## Features

- `shader-authoring`: compiles `shader_registry` (`SHADER_VARIANT_SETS`,
  `RENDER3D_VARIANT_SETS`) and the `shader_source` helpers; on in the
  `-shader-aot` crates and dev-dependency edges.
- `profiler-gpu` turns on `acacia-render/profiler-gpu` (on through the
  rendering editors); `profiler-tracy` adds a Tracy scope around
  `warm_scene`, and no workspace crate turns it on.

## Testing

- `src/tests/` mirrors the modules; GPU tests take a device from
  `acacia-gpu-test-support`.
- `tests/integration/`: graph compilation of the advanced pass set,
  failure modes (overlapping decals, SSAO without lighting, a zero froxel
  grid), `insta` snapshots of the pass order and the LOD dither, the
  complementary dither of a crossfade's two levels, the `SortKey` round
  trip, and `lighting_ibl_variant` (`shader-authoring`).
- Steps: `breadth.acacia-material` (needs a GPU adapter),
  `breadth.acacia-material.advanced-graph`,
  `breadth.acacia-material.shader`; by exact test name
  `gpu.material-texture-lifetime`, `gpu.material-camera-renderer`,
  `gpu.material-lod-mesh`, `gpu.material-instance-upload-dedup`,
  `gpu.material-unlit-vertex-override`; by module
  `gpu.material-sky-cubemap`, `gpu.material-light-upload`. Pixel tests of
  these pipelines run in `acacia-rendering3d-shader-aot`.

## Entry points

- `UnlitPlugin`, `LitPlugin`, `PbrPlugin`, added in that order by
  `acacia-runtime` for the `acacia-rendering3d` package;
  `AdvancedRenderingPlugin` for the opt-in decal, depth-copy, SSAO,
  contact-shadow and SSR passes.
- `warm_scene`, a `ScenePreparers` hook; `init_gpu_pipeline_resources`,
  also called by `acacia-rendering3d-ffi`.
- `SHADER_VARIANT_SETS`, read by `acacia-rendering3d-shader-aot`.
