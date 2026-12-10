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
- Turns renderers into `DrawLists` and registers the 3D render features:
  shadows, clusters, G-buffer, deferred and forward passes, sky, probes,
  decals, contact shadows, subsurface diffusion and object motion.
- Builds no meshes or cameras (`acacia-render3d`), lights
  (`acacia-light3d`) or post effects (`acacia-post`). Holds no C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `plugin`, `lit_plugin`, `pbr_plugin`, `advanced_plugin` | `UnlitPlugin`, `LitPlugin`, `PbrPlugin` and the opt-in `AdvancedRenderingPlugin` (`AdvancedRenderingConfig`) |
| `material`, `loader`, `unlit`, `lit`, `pbr`, `stylized` | `Material`, `MaterialStore`, `MaterialPassInfo` routing, `MaterialGpuSignature`; each kind's uniforms, pipeline resources and `.acaciadata` loader |
| `project_material` | Authored materials over `MaterialShader` and `MaterialInstance`: stores, runtime overrides, GPU bind groups and pipelines |
| `draw`, `sort_key` | `DrawCommand`, `DrawLists`, `MaterialBindGroupStore`; the 64-bit `SortKey` |
| `systems` | PreRender systems (material sync, camera uniforms, draw collection, static instance draws) and `render3d_pipeline_system` with its frame plan and probe-face capture |
| `features`, `pbr_features` | `OpaqueUnlitFeature` (unlit, lit, stylized, authored opaque), `TransparentFeature`; `GBufferFeature`, phase-1 depth copy, phase-2 G-buffer, `DeferredLightingFeature`, depth-normal, forward opaque, forward HiZ, transmissive PBR |
| `opaque_batches`, `bindless` | `OpaqueBatches`, `OpaqueCompactionFeature`, per-view HiZ history and two-phase HiZ culling, indirect multi-draw helpers, and the bindless texture array |
| `light_buffer`, `light_clusters`, `lighting_group`, `shadow_feature` | `LightBuffer3D` and `GpuLight3D`, clustered light lists, bind group 1 of every lit pass, shadow maps and casters |
| `sky_feature`, `skybox_load`, `reflections`, `baked_indirect` | Sky pass, cubemap sky, baked and realtime reflection probes, lightmaps and probe volumes |
| `decal_feature`, `contact_shadows`, `subsurface`, `diffusion_profile`, `scene_color`, `object_motion` | Screen-space and per-surface effects; the scene-color pyramid the transmissive pass samples; motion vectors |
| `camera_uniforms`, `binding_layouts`, `vertex_media`, `gpu_init`, `retarget`, `warmup` | Camera uniforms, shared layouts, `init_gpu_pipeline_resources`, pipelines that follow the target settings, `warm_scene` |
| `shader_registry`, `shader_package`, `authored_features`, `zone_overrides` | WGSL variant sets; baked package lookup; authored feature constructors; the contact-shadow zone override |

## Key types

- `Material` and `MaterialStore`: type-erased materials by `MaterialId`;
  `MaterialPassInfo` and `MaterialPassMask` choose their passes.
- `DrawLists`, `DrawCommand`: per-pass draws (only transparent lists sort on CPU).
- `OpaqueBatches`, `OpaqueCompactionFeature`: per-view batch plan over `MeshPool`, compacted by `VisibilityBitset3D` on the main view or GPU frustum/layer culling on extra cameras and probe captures.
- `AuthoredMaterialStore`, `AuthoredMaterialGpuStore`: authored material assets and prepared GPU state.

## Flow

1. PreRender, in set order: `RetargetMaterialPipelines`,
   `PrepareInstanceTable`, `UploadStaticInstances`, `PrepareCameraUniforms`
   (after `FrustumCull` and `PrepareZones`), `InvalidateMeshGpuCache`,
   `SyncMaterialAssets`, `SyncDiffusionProfiles`,
   `PrepareAuthoredMaterials`, `CollectDrawLists`, `UploadInstanceTable`,
   `PrepareShadows`, `PrepareLights`, `PrepareBakedIndirect` and
   `BuildOpaqueBatches`. Exclusive systems size the scene-color pyramid and
   prepare reflections and the sky.
2. Render: `render3d_pipeline_system` hands `acacia-render` a frame plan:
   one output per `Camera3D` job, the jobs `InterleavedCameraJobs` adds or
   one default output, plus the realtime reflection captures; the views go
   to `FrameRenderViews`. Each output runs its `RenderOutputPreparers`
   (camera uniforms, shadow output, object motion, SSR), then the features.
3. Frame end: `acacia-post` reads back luminance and adapts exposure.

## Invariants and decisions

1. Plugin order is `UnlitPlugin`, `LitPlugin`, `PbrPlugin`. The first
   holds the stores, loaders and the feature list; `PbrPlugin` inserts
   `ReflectionProbesFeature` before `acacia::light_clusters`.
2. `MaterialPassInfo::for_builtin_with_lobes` is the one routing table.
   Opaque PBR goes to the G-buffer unless it has lobes the slab cannot hold
   (`MATERIAL_SLAB_LOBE_FLAGS`), then forward opaque; transmission goes to
   the transmissive pass, keeping depth and shadows: it is not blending.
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
6. Opaque passes (`GBuffer`, `DepthNormalPrepass`, `OpaqueUnlit`, `ForwardOpaquePbr`,
   `ForwardTransmissive`, `AuthoredOpaque`) and shadow depth passes (`ShadowFeature`
   atlas tiles, cascade arrays, spot and point shadow views) batch by `(pipeline, material, mesh)`
   with static geometry in `MeshPool`. `opaque_compact.wgsl` compacts visible `VisibilityBitset3D`
   rows on the main view (with single-sampled two-phase HiZ occlusion on Deferred around a
   mid-frame `HiZBuildFeature` rebuild and forward HiZ history on Forward/ForwardPlus), GPU-culls
   frustum planes and `culling_mask` on extra cameras and probe captures, and union-culls shadow
   views (1..=8 frusta) with caster LOD from `InstanceTable`, drawing via indirect multi-draw or
   aligned slices. `ObjectMotionFeature` draws rigid opaque batches from the compacted buffers.
7. Missing lighting inputs bind placeholders that change nothing: zeroed
   shadow uniforms, zero sky irradiance, an occlusion of 1.
8. `retarget_material_pipelines` rebuilds pipelines built for other
   formats or sample counts before anything binds them this frame.
9. `shader-authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`). The crate forbids `unsafe`.
10. Crossfading meshes (`LodCrossfade` non-zero) on lit, stylized or PBR
    materials draw their current level from their primary `InstanceTable`
    slot (`+factor`) and the next coarser level from a secondary slot
    (`-factor`) via complementary `lod_dither_discard`; only the current
    level casts shadows. Unlit, authored, deformed, skinned, billboard and
    static draws draw one level. Billboards read `INSTANCE_FLAG_BILLBOARD`
    and extents from `InstanceTable` and orient per view in vertex shaders.

## Dependencies

- `acacia-render3d`, `acacia-light3d`, `acacia-post` (`post3d`),
  `acacia-render` (`immediate`), `acacia-mesh`, `acacia-gpu`, `acacia-rhi`,
  `acacia-shader`, `acacia-image`, `acacia-loader`, `acacia-zone`,
  `acacia-node`, `acacia-ecs`, `acacia-app`, `acacia-core`,
  `acacia-binary`, `acacia-value`; `acacia-wgsl-minify` to build.
- `dependency_contract` keeps it out of `acacia-zone` and `acacia-zone-editor`.
- Dependents: `acacia-runtime`, `acacia`, `acacia-rendering3d-ffi`,
  `acacia-rendering3d-editor`, `acacia-rendering-editor`, `acacia-lightbake`,
  `acacia-world-hydrate`, `acacia-line`, `acacia-environment`, `acacia-terrain`,
  `acacia-water`, `acacia-tween`, `acacia-build`, `acacia-editor-manifest`,
  `acacia-acceptance` and the rendering3d, vfx and tilemap `-shader-aot` crates.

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
- `tests/integration/`: advanced graph compilation, failure modes,
  pass-order and LOD-dither snapshots, complementary crossfade dither,
  `SortKey` and `lighting_ibl_variant` (`shader-authoring`).
- Steps: `breadth.acacia-material` (GPU), `breadth.acacia-material.advanced-graph`,
  `breadth.acacia-material.shader`, `gpu.material-texture-lifetime`,
  `gpu.material-camera-renderer`, `gpu.material-lod-mesh`,
  `gpu.material-sky-cubemap`, `gpu.material-light-upload`. Pixel tests
  run in `acacia-rendering3d-shader-aot`.

## Entry points

- `UnlitPlugin`, `LitPlugin`, `PbrPlugin`, added in that order by
  `acacia-runtime` for the `acacia-rendering3d` package; the opt-in
  `AdvancedRenderingPlugin` (decal, depth-copy, SSAO, contact-shadow, SSR).
- `warm_scene`, a `ScenePreparers` hook; `init_gpu_pipeline_resources`,
  also called by `acacia-rendering3d-ffi`.
- `SHADER_VARIANT_SETS`, read by `acacia-rendering3d-shader-aot`.
