# acacia-material

The 3D scene renderer above the mesh layer: material types and loaders, draw collection and routing,
lighting, shadow, sky and reflection passes, and the `Render` system that draws every 3D camera.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns the `Material` trait, the four built-in kinds (`UnlitMaterial`, `LitMaterial`,
  `PbrMaterial`, `StylizedMaterial`), project-authored materials
  (`AuthoredMaterialAsset`) and diffusion profiles.
- Turns renderers into `DrawLists` and registers the 3D render features: shadows,
  clusters, G-buffer, deferred and forward passes, sky, probes, decals, contact shadows,
  subsurface diffusion and object motion.
- Builds no meshes or cameras (`acacia-render3d`), lights (`acacia-light3d`) or post
  effects (`acacia-post`). Holds no C ABI.

## Layout

| Module | Responsibility |
|---|---|
| `plugin`, `lit_plugin`, `pbr_plugin`, `advanced_plugin` | `UnlitPlugin`, `LitPlugin`, `PbrPlugin` and the opt-in `AdvancedRenderingPlugin` (`AdvancedRenderingConfig`) |
| `material`, `engine`, `loader`, `unlit`, `lit`, `pbr`, `stylized` | `Material` (sealed via `engine::MaterialEngine`), `MaterialStore`, `MaterialPassInfo` routing, `MaterialGpuSignature`; `MaterialUniforms`, the group-3 block each kind packs in `MaterialEngine::gpu_uniforms`, its sRGB colors as linear light, apart from the buffer and bind group made from it; engine GPU/validation helpers and `engine::builtin_fields`, the field table bindgen generates from the `[[material_properties]]` of `material.toml`; each kind's accessors, uniforms, pipeline resources and `.acaciadata` loader |
| `shader_graph_compiler`, `shader_subgraph` | `ShaderGraphCompiler` (`graph-authoring`), the `GraphCompiler` `acacia-graph-import` registers for Shader Graph sources: publishes `acacia-shader`'s `compile_shader_graph` result as a `Shader` surface provider and the `material.acaciadata` `MaterialShader` that draws it, of its master's surface (`Pbr` with the lobes its output node is fed, or `Unlit`); it lives above `acacia-shader` because a graph publishes a material. A Shader Subgraph publishes a `ShaderSubgraph` instead: the inputs and outputs, with types and defaults, its Subgraph nodes show |
| `project_material` | Authored materials over `MaterialShader` and `MaterialInstance`: stores, GPU bind groups, whose buffers hold `MaterialShader::linear_uniform_words`, and pipelines |
| `draw`, `sort_key` | `DrawCommand`, `DrawLists`, `MaterialBindGroupStore`; `ObjectMaterialStore` (group-3 bind groups for texture and authored overrides, where a runtime texture samples with its own filter and wrap mode; uniform-only built-in overrides go to `ObjectUniformTable` in `acacia-render3d`, `src/draw/material_bind_groups/object_materials.rs`); the 64-bit `SortKey` |
| `systems` | PreRender systems (material sync for mesh, instanced, billboard and decal renderers and static batches, the binding layout and values of each loaded material published to `MaterialBindingLayouts`, camera uniforms, draw collection resolving asset and `RuntimeMeshRegistry` meshes, static instance draws for opaque/cutoff built-in and authored opaque/custom passes); the `Camera3D` kind cameras, ordered by `(priority, Reverse(entity.index()))` and clearing to the linear light of their sRGB color, and their frame steps (`src/systems/frame_plan.rs`), and probe-face capture |
| `features`, `pbr_features`, `render_graph_executor` | `AcaciaOpaqueFeature` (authored on public `RenderGraph` verbs via `draw_renderer_list`), `AcaciaTransparentFeature` (GPU cull, `KeyedSort` sort, compaction); `MaterialRenderGraphExecutor` (`RenderGraphMaterialExecutor` backend for renderer lists with `CullingResults` filtering, the linear pass globals and blit tint over each object's overrides, `draw_mesh`, and material blits); `AcaciaGBufferFeature`, phase-1/2, `AcaciaDeferredLightingFeature`, depth-normal, forward opaque/HiZ/transmissive PBR |
| `opaque_batches`, `bindless` | `OpaqueBatches`, `AcaciaOpaqueCompactionFeature`, transparent cull/sort planning, per-view HiZ history and two-phase HiZ culling, indirect multi-draw helpers, and the bindless texture array |
| `light_buffer`, `light_clusters`, `light_cookies`, `lighting_group`, `shadow_feature` | `LightBuffer3D` and `GpuLight3D` (skipping `LightBakeMode::Baked` lights in light upload and shadow slot preparation; `params.x` holds `LIGHT_FLAG_CLOUD_SHADOW`; `extra` holds `layer_mask`, cookie/IES slots and volumetric intensity), clustered light lists (directional lights first, acute spot-cone culling, strongest local lights kept by upper-bound cluster illuminance past `max_lights_per_cluster`), `LightCookies3D` / `prepare_light_cookies` (`GpuLightCookie`, `LightCookieTable` over `acacia_render::CookieAtlas` and `decode_ies_rgba8`, releasing GPU state when unused), bind group 1 of every lit pass (scenes without cookies keep their exact non-cookie variant and bind no cookie resources; active cookies build their pipelines lazily and drop SSR then cookies before shadows under tight texture limits, logging once per cause), shadow maps and casters; the shadow settings schema and the Camera3D settings hook that makes an enabled shadow entry's configuration the world's and builds the material pipelines again, and removes the world's `ShadowConfig` once the Camera3D pipeline draws no shadow pass, so no light takes a shadow slot; `apply_shadow_options` (`EarlyUpdate`), the world's configuration built again once `acacia-light3d`'s `Shadows` options change; `output_shadow_config`, an output's configuration with its camera's overrides of the per-output settings laid over the renderer's and the options (`src/shadow_feature/settings.rs`) |
| `sky_feature`, `skybox_load`, `reflections`, `baked_indirect` | Sky pass, cubemap sky, baked and realtime reflection probes, lightmaps and probe volumes |
| `decal_feature`, `contact_shadows`, `subsurface`, `diffusion_profile`, `scene_color`, `object_motion` | Screen-space and per-surface effects, decals with the linear light of their sRGB base color; the scene-color pyramid the transmissive pass samples; motion vectors |
| `camera_uniforms`, `binding_layouts`, `vertex_media`, `gpu_init`, `retarget`, `surface_programs`, `warmup` | Camera uniforms, shared layouts, `init_gpu_pipeline_resources`, pipelines that follow the target settings, the PBR and unlit pipelines of each program and material layout, `warm_scene`, `SceneWarmupError` |
| `shader_registry`, `surface_variants`, `shader_package`, `authored_features`, `zone_overrides` | WGSL variant sets and the `SurfaceShaderContract` of each `SurfaceShaderKind`; the PBR and unlit define sets, for engine and authored surfaces; baked package lookup; the descriptor and constructor of each authored 3D feature, with `post3d` and indirect draws, each zone override checked as its feature's blendable subset, the temporal resolve the default the screen-space anti-aliasing replaces; the 3D renderer's settings, which are none, marking a composition that draws Camera3D; the contact-shadow zone override |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Material` and `MaterialStore`: type-erased materials by `MaterialId`; `MaterialPassInfo` and `MaterialPassMask` choose their passes.
- `DrawLists`, `DrawCommand`: per-pass draw commands in entity order, each with its `DrawShader` (engine or authored surface program).
- `OpaqueBatches`, `AcaciaOpaqueCompactionFeature`: per-view opaque, shadow and transparent batch plans over `MeshPool`, compacted on the GPU.
- `AuthoredMaterialStore`, `AuthoredMaterialGpuStore`: authored assets and GPU state. Built-in 3D passes draw `OPAQUE`/`TRANSPARENT`; custom `MaterialPassTag` draws route to `DrawLists::authored_custom` for `RenderGraph`.

## Flow

1. PreRender, in set order: `RetargetMaterialPipelines`, `PrepareInstanceTable`,
   `UploadStaticInstances`, `PrepareCameraUniforms` (after `FrustumCull` and
   `PrepareZones`), `InvalidateMeshGpuCache`, `SyncMaterialAssets`,
   `PublishMaterialLayouts`, `BindMaterialOverrides` (`acacia-render3d`),
   `SyncDiffusionProfiles`, `PrepareAuthoredMaterials`, `PrepareObjectMaterials`,
   `CollectDrawLists`, `UploadInstanceTable`, `PrepareShadows`, `PrepareLightCookies`, `PrepareLights`,
   `PrepareBakedIndirect`, `BuildOpaqueBatches`. `PrepareSceneColor` follows
   `CollectDrawLists`. Exclusive systems prepare reflections and the sky.
2. Render: `UnlitPlugin` registers the `Camera3D` cameras with
   `CameraRenderers` (an overlay at its base's priority) and the frame steps
   their outputs read with `RenderOutputPreparers`: receiver views, probe
   capture plans and environment passes, then the captures before any camera.
   `acacia_render::render_pipeline_system` renders them. Each output runs its
   `RenderOutputPreparers` (camera uniforms, shadow output, object motion,
   SSR), then the features.
3. Frame end: `acacia-post` reads back luminance and adapts exposure.

## Invariants and decisions

1. Plugin order is `UnlitPlugin`, `LitPlugin`, `PbrPlugin`. The first holds the stores,
   loaders and the feature list; `PbrPlugin` adds `AcaciaReflectionProbesFeature`, which
   draws at `PrePasses` before `acacia::light_clusters`.
2. `MaterialPassInfo::for_builtin_with_lobes` is the one routing table, for authored PBR
   and unlit surfaces too. Opaque PBR goes to the G-buffer unless it has lobes the slab
   cannot hold (`MATERIAL_SLAB_LOBE_FLAGS`), then forward opaque; transmission goes to
   the transmissive pass, keeping depth and shadows: it is not blending. An
   object's overrides change uniforms and textures, never lobes or passes, so
   shaders branch on the flags and shading model of the shared material uniform,
   which keeps the texture samples inside those branches in uniform control flow.
3. GPU layouts are mirrored by hand: `MATERIAL_FLAG_*` match `shaders/pbr/gbuffer.wgsl`
   (which packs the 31-bit 1-based `receiver_slot` and bit-31 `GBUFFER_RECEIVER_NO_LIGHTMAP`
   flag into `albedo.zw` so `pbr/lighting.wgsl` resolves `gi_index` and `layer_mask` from
   `InstanceTable`, or reads inline layers when `model.r` selects `SHADING_MODEL_INLINE_LAYERS`);
   `GpuLight3D` matches `shaders/light/data.wgsl` and `shaders/public/render/lighting.wgsl`;
   `CameraUniforms` matches WGSL.
4. Pipelines come from baked packages in the `ShaderVariantCache`
   library; `UnlitPlugin` panics when a package is rejected. WGSL sources
   compile in only with `shader-authoring`, from the minified copies
   `build.rs` mirrors out of `shaders/`, through one `compose` path.
5. Without a complete GPU context `UnlitPlugin` inserts only `DrawLists`
   and the GPU systems return early, so the plugins run headless.
6. Opaque (`GBuffer`, `DepthNormalPrepass`, `Unlit`, `ForwardOpaquePbr`,
   `ForwardTransmissive`, `AuthoredOpaque`) and shadow passes batch by
   `(pipeline, material, mesh)` over `MeshPool`: `opaque_compact.wgsl` compacts
   `VisibilityBitset3D` on the main view (two-phase or forward HiZ), GPU-culls
   extra cameras/probes, and union-culls shadow views (1..=8 frusta) with table
   LOD (`AcaciaObjectMotionFeature` reuses rigid batches). `AcaciaTransparentFeature` culls
   (`transparent_cull_sort.wgsl`), sorts back to front via `KeyedSort` and compacts indirect draws per view.
7. Missing lighting inputs bind placeholders that change nothing: zeroed light buffer
   and shadow uniforms, zero sky irradiance, an occlusion of 1.
8. `retarget_material_pipelines` rebuilds pipelines built for other formats or sample
   counts before anything binds them this frame.
9. The tooling features `shader-authoring` and `graph-authoring` stay off game-linked
   edges (`edge-feature-purity`). The crate forbids `unsafe`.
10. Crossfading meshes (`LodCrossfade` non-zero) on lit, stylized or PBR materials draw their current
    level from a primary `InstanceTable` slot (`+factor`) and the next coarser level from a secondary
    slot (`-factor`) via `lod_dither_discard`; only the current level casts shadows. Unlit, deformed,
    skinned, billboard and static draws and explicit authored passes draw one level: under a vertex
    override (static morphs, cloth) the primary mesh, whose vertices the override deforms; skinned,
    the `LodIndex` level once uploaded and `maps_level` accepts it, else the base mesh. Billboards
    orient per view in vertex shaders.
11. A script's `draw_mesh` instances bind as one `InstanceData` storage buffer, so the executor skips a
    count past `max_storage_buffer_binding_size` with a `RenderGraphError::InvalidInstanceCount` warning
    before allocating and reserves the records fallibly; `acacia-render` does not know the record size.
12. Shadow settings layer renderer < `Shadows` options < camera; a camera overrides per-output settings only.
    Per-light `ShadowBias` overrides `ShadowBuffer` slots (`cascade_bias`, `local_bias`) and depth-pass pipelines
    via `shadow_depth_bias_state` (bounded cache); directional PCF/PCSS applies a texel-scaled geometric-normal
    offset (vertex normal in forward, depth-reconstructed in deferred). Shadow passes pair front-face-culled
    (`On`/`ShadowsOnly`, `FrontFace::Cw` on mirrored cube faces) and cull-disabled (`TwoSided`/`double_sided`)
    pipelines; point and area lights share `shadow_point_cubes` (8 cubes; area emitters cull back-hemisphere faces);
    `ShadowsOnly` skips `DrawLists`; `INSTANCE_FLAG_NO_RECEIVE_SHADOWS` suppresses shadow maps and contact shadows.

## Dependencies

- `acacia-render3d`, `acacia-light3d`, `acacia-post` (`post3d`), `acacia-render` (`immediate`), `acacia-mesh`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`, `acacia-image`, `acacia-loader`, `acacia-zone`, `acacia-node`, `acacia-ecs`, `acacia-app`, `acacia-core`, `acacia-binary`, `acacia-value`; `acacia-graph` with `graph-authoring`; `acacia-wgsl-minify` to build. `dependency_contract` keeps it out of `acacia-zone` and `acacia-zone-editor`.
- Dependents: `acacia-runtime`, `acacia`, `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`, `acacia-rendering-editor`, `acacia-lightbake`, `acacia-world-hydrate`, `acacia-line`, `acacia-environment`, `acacia-terrain`, `acacia-water`, `acacia-build`, `acacia-import`, `acacia-graph-import`, `acacia-shader-test-support`, `acacia-editor-manifest` and the rendering3d, vfx and tilemap `-shader-aot` crates.

## Features

- `shader-authoring`: compiles `shader_registry` (`SHADER_VARIANT_SETS`, `RENDER3D_VARIANT_SETS`, `surface_shader_contract`) and `shader_source` helpers; on in `-shader-aot` crates and dev-dependency edges.
- `graph-authoring`: `shader_graph_compiler` and `shader_subgraph`; on in `acacia-graph-import` and `acacia-shader-test-support`.
- `profiler-gpu`: turns on `acacia-render/profiler-gpu` (on through rendering editors).

## Testing

- `src/tests/` mirrors the modules; GPU tests take a device from
  `acacia-gpu-test-support`.
- `tests/integration/`: advanced graph compilation, failure modes, pass-order and LOD-dither snapshots,
  complementary crossfade dither, `SortKey` and `lighting_ibl_variant` (`shader-authoring`).
- Steps: `breadth.acacia-material` (GPU), `breadth.acacia-material.advanced-graph`,
  `breadth.acacia-material.shader`, `gpu.material-texture-lifetime`, `gpu.material-object-groups`,
  `gpu.material-camera-renderer`, `gpu.material-lod-mesh`, `gpu.material-sky-cubemap`,
  `gpu.material-light-upload`, `gpu.material-reflection-table`. Pixel tests run in `acacia-rendering3d-shader-aot`.

## Entry points

- `UnlitPlugin`, `LitPlugin`, `PbrPlugin` (`acacia-runtime`); opt-in `AdvancedRenderingPlugin`.
- `warm_scene`, `init_gpu_pipeline_resources` and `SHADER_VARIANT_SETS` (`-shader-aot`); `register_authored_feature_constructors` (`acacia-build`, `acacia-runtime`).
- `script`: opt-in script surface re-exporting `ContactShadowOverride` and `DiffusionProfile`.
