# acacia-render3d

The 3D render domain above `acacia-render`: authored 3D components and
descriptors, camera selection and exposure, CPU culling and LOD, the
persistent GPU instance table, mesh upload, GPU culling and indirect
draws, and GPU deformation (skinning, morph targets, surface frames).

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `Camera3D`, `MeshFilter`, `MeshRenderer`, `InstancedMeshRenderer`,
  `SkinnedMeshRenderer`, `BillboardRenderer`, `Decal`, `Skybox`,
  LOD components, `RuntimeMesh` (`RuntimeMeshRegistry`,
  `MeshRef`, `MeshData`, whose vertex colors are linear) and `acacia.render3d.*` descriptors.
- Picks the camera a frame draws, culls renderers against its frustum,
  selects LOD levels and syncs instance records for the draw passes.
- Uploads meshes as `acacia-mesh`'s `SurfaceVertex` stream and evicts
  unreferenced ones; holds camera exposure (`ExposureSettings`,
  `CameraExposure`, `AutomaticExposure` and its zone override).
- Provides GPU cull and indirect-draw features, resident static batches,
  and the compute deformer (morphs and skinning for skinned renderers,
  static-mesh morphs, position streams such as cloth, rebuilt frames).
- Holds each renderer's `MaterialOverrides`; draws no materials, lights or
  post effects (`acacia-material`, `acacia-light3d`, `acacia-post`).

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `RenderPlugin3D`: installs render core, `LightPlugin3D`, components, `RuntimeMeshRegistry`, `InstancedMeshSyncState`, resources, `ExposureOverride` zone schema, PreRender systems and PostRender `RuntimeMeshRelease` |
| `camera3d`, `camera_lens`, `camera_serde` | `Camera3D` (`aspect`, `orthographic_size`, `renderer`, screen/ray math, `native-scripts` `script_world` calls, `Camera3DError`), `ProjectionType`, `CameraOverlayStack`, `CameraLens`, camera descriptor |
| `camera_selection3d` | `main_camera_3d`, `render_camera_3d`, `window_main_camera_3d`, `ExclusiveCamera3D`, `CaptureCamera3D`, the active frustum |
| `exposure` | `ExposureSettings`, `CameraExposure`, `AutomaticExposure`, `adapt_automatic_exposure`; `ExposureOverride` for zones |
| `components`, `decal`, `skybox`, `node_descriptors`, `mesh_filter_serde`, `mesh_renderer_serde` | Authored render components and descriptors (using `acacia_core::ShadowCastingMode`, rejecting legacy `CastsShadows`) |
| `navigation` | `GENERATE_RENDER3D_NAVIGATION_SET`, `mesh_filter_navigation_sources_system`: extracts `NavMeshSource3D` from active `MeshFilter`s under `NavMeshSurface3D` (`navigation-3d`) |
| `material_overrides`, `src/engine/material_overrides.rs` | `MaterialOverrides`, `MaterialPropertyKey`, the generated `*_material_keys` and built-in layout rows, `MaterialOverrideError`, the `ScriptCtx` calls (`native-scripts`); the `check_*`/`apply_*` writes, `MaterialBindingLayouts`, `MaterialOverrideIndex`, `bind_material_overrides` |
| `systems`, `visibility` | `sync_referenced_mesh_assets`, `frustum_cull_system`, `cull_3d_entities` (`Camera3D` script culler), `VisibilityBitset3D`, `render_bounding_sphere` |
| `lod` | `LodIndex`, `LodCrossfade`, `LodConfig`, `lod_bridge_system`, `lod_select_system`, `lod_screen_size` |
| `instance_table`, `instance_buffer`, `object_uniforms`, `static_instances`, `instanced_mesh` | `InstanceTable` (`sync_instance_table`, `upload_instance_table`); `InstanceData` and `InstanceBuffer`; `ObjectUniformTable`; `StaticInstanceBatches`; `InstancedMeshRenderer` (`InstanceSpace`, `InstancedMeshError`, `sync_instanced_mesh_renderers_system`) |
| `mesh_ref`, `runtime_mesh` | `MeshRef`, `MeshKind`, `MeshData` (`generate_normals`), `RuntimeMesh`, `RuntimeMeshError`, `RuntimeMeshRegistry`, `RuntimeMeshHandle`, `ScriptCtx` calls (`native-scripts`) |
| `gpu_mesh`, `mesh_pool` | `GpuMesh`, `MeshGpuStore` (asset + revisioned runtime meshes), `MeshVertexOverrideStore`; `MeshPool` persistent vertex/index pool |
| `gpu_cull`, `indirect` | `AcaciaGpuCullFeature` (`MultiBatchCull`, `TwoPhaseCull`); `AcaciaIndirectDrawFeature` (sized by its `max_draws` and `compact_draws` settings), `CulledDraws`, `dispatch_indirect_draws` |
| `skinned_mesh` | `SkinnedMeshRenderer`, `AcaciaSkinnedMeshDeformFeature`, `SkinnedMeshGpuStore`, `SkinnedMeshPipelineError`; `morph` (`MorphTargetSet`), `inputs` (each entity's input buffer: a start word per drawn vertex and one past the last, a joint and a weight word per skin influence, then morph weights and skin matrices; a skinned vertex without weight leaves the renderer undeformed), `shared`, `static_morph`, `position_stream`, `topology`, `pipeline` |
| `environment_passes`, `global_illumination`, `volumetric_medium` | `EnvironmentPasses` and `EnvironmentPrepareError` the environment hands the sky feature; `GlobalIllumination`; `VolumetricMedium` |
| `shader_registry` | `VARIANT_SETS`: `gpu_cull`, `skinned_deform` and `skinned_surface_frame` (with `shader-authoring`) |
| `src/script.rs`, `src/engine.rs` | Explicit script API re-exports; engine-facing camera, `MeshFilter`, `MeshRenderer` bake layout, `InstancedMeshRenderer`, `MeshRef` wire, morph, exposure and cloud helpers |

## Key types

- `Camera3D`: projection, viewport, `TextureRef` target, priority, lens (FOV, clip planes, optics), shutter, ISO, exposure and `EnvironmentEffects`.
- `MeshFilter`, `MeshRenderer`, `InstancedMeshRenderer`: `MeshRef` (asset or runtime), LODs on `MeshFilter`; material, sort, `ShadowCastingMode` (`On`, `Off`, `TwoSided`, `ShadowsOnly`), `receive_shadows`, GI; `InstancedMeshRenderer` syncs up to 1,000,000 `Local`/`World` transforms into `StaticInstanceBatches`. `RuntimeMesh`/`RuntimeMeshRegistry`: owned in-memory geometry (never `AssetServer`), freed on `PostRender`.
- `InstanceTable`: resident `InstanceData` records (per-entity, crossfade, static batch). `MeshGpuStore`: uploaded GPU meshes; `MeshPool`: persistent vertex/index buffers fed on the GPU via `SpanAllocator`.
- `MorphTargetSet`: morph targets behind `MorphTargetSource`, per-target
  delta extents; a renderer names only its active `MorphWeight`s.
- `SkinnedMeshGpuStore`: persistent GPU output of skinned renderers
  (`prepare`, `maps_level`), static morphs and position streams.

## Flow

1. PreRender: `SyncMeshAssets` resolves mesh ids. After `UpdateCameraAspect`,
   `PropagateTransforms` and `PrepareZones`, `FrustumCull` fills
   `VisibilityBitset3D`. `LodBridge` fills `lod_meshes`, `LodSelect` writes
   `LodIndex`/`LodCrossfade`, `SyncInstanceTable` rebuilds dirty records.
2. `SyncInstancedMeshes` mirrors changed `InstancedMeshRenderer`s into
   `StaticInstanceBatches` (keeping reserved ranges across `visible_count`
   changes, settling `previous_model_matrix` after one frame).
   `UploadStaticInstances` writes static batches into `InstanceTable` beside
   `EvictMeshGpu`; `BindMaterialOverrides` runs between `SyncMaterialAssets`
   and draw lists. With `navigation-3d`, `GenerateRender3DNavigation` runs
   between `SyncMeshAssets` and `CHECK_EMPTY_NAV_SURFACES_3D_SET`.
   PostRender: `RuntimeMeshRelease` drains dropped handles.
3. Render: `AcaciaSkinnedMeshDeformFeature` runs `skinned_mesh_deform` and
   `mesh_surface_frame`, writing `SKINNED_DEFORMATION_READY`.

## Invariants and decisions

1. `RenderPlugin3D` builds once: a second add returns early. Every mesh uploads
   as one interleaved `SurfaceVertex` stream (lightmap UVs included); asset events
   invalidate asset uploads, runtime meshes re-upload on revision change, `PostRender`
   drains dropped `RuntimeMesh` handles (including off-thread finalizers routed by `FinalizerRouter`), and every 30 frames unreferenced meshes free.
2. CPU culling, LOD and draws share `render_bounding_sphere`; deformed
   meshes with non-finite bounds are never culled. Level 0 draws the primary
   mesh and level `L + 1` its `lods[L]` (`engine::mesh_filter_lod_mesh`; primary
   under a `MeshVertexOverrideStore` override), taking over below
   `lods[L].screen_threshold` times viewport height, else `LOD0_SCREEN_THRESHOLD`
   halved by `LOD_CROSSOVER_RATIO` per level, with `LodConfig` hysteresis and
   `LodCrossfade`; no frame target skips it. Runtime meshes carry no LODs and never serialize.
3. The main camera is the highest-priority enabled base camera
   `ExclusiveCamera3D` admits (ties to lower entity index); without one,
   `FrustumCull` takes the highest-priority admitted camera. GPU culling is
   single-phase against prior-frame Hi-Z unless `TwoPhaseCull` is set;
   `CullParams` matches `shaders/cull/gpu_cull.wgsl`. Indirect draws use
   multi-draw when supported and fall back to per-batch
   `draw_indexed_indirect`. Static batches allocate coalesced `InstanceTable` ranges capped at
   the device storage binding limit (skipping an overflowing batch with one error while others
   draw), billboards set `INSTANCE_FLAG_BILLBOARD`, `receive_shadows == false` sets
   `INSTANCE_FLAG_NO_RECEIVE_SHADOWS` (copied to crossfade slots), and 3D pipelines bind
   `ObjectUniformTable` at group 2 binding 0 and the table at binding 1. `FrustumCull` skips `ShadowsOnly`.
4. Passes reading skinned vertices depend on `SKINNED_DEFORMATION_READY`
   (`depend_on_skinned_deformation`). Deformation outputs persist across
   frames and dispatch only on input changes; a skinned LOD switch has no
   crossfade or previous vertices, and a level's map and the skin both cover
   the base mesh. Morph deltas sum from zero in active-weight order, then
   skin; morph bounds add per-target weighted extents to the base box (exact
   for one target at non-negative weight, never smaller otherwise). Static
   morphs keep one output buffer in `MeshVertexOverrideStore`; the
   surface-frame kernel rebuilds normals for position-only meshes and position
   streams, and tangents past authored ones like `acacia-mesh`.
5. Each `MeshRenderer`, `BillboardRenderer` and `Decal` requires an unsaved
   `MaterialOverrides`. Each entry names the layout it was checked against,
   or none while held for an unloaded material; the bind judges held entries
   and removes those of another layout. Draws use no unchecked entry.
6. `dependency_contract` keeps the crate out of `acacia-zone`,
   `acacia-zone-editor`, `acacia-editor`, `acacia-editor-host` and
   `acacia-editor-app`. `shader-authoring` stays off on game-linked edges
   (`edge-feature-purity`). Forbids `unsafe`.

## Dependencies

- `acacia-render`, `acacia-node`, `acacia-zone`, `acacia-light3d`, `acacia-mesh`,
  `acacia-gpu`, `acacia-rhi`, `acacia-shader`, `acacia-loader`, `acacia-ecs`, `acacia-app`, `acacia-core`,
  `acacia-binary`, `acacia-api-desc`, `acacia-derive`, `acacia-script-host`, `acacia-navigation`/`3d`, `glam`, `bytemuck`, `serde`, `thiserror`, `tracing`; `acacia-wgsl-minify`.
- Dependents: `acacia-material`, `acacia-post`, `acacia-runtime`, `acacia`,
  `acacia-world-hydrate`, `acacia-lightbake`, `acacia-rendering3d-{ffi,editor}`,
  `acacia-rendering-editor`, `acacia-editor-manifest`, animation/cloth/particle/line/terrain/tilemap/environment/tween crates, `acacia-build`, 3D `-shader-aot` crates.

## Features

- `authoring`: dimensioned descriptors. `shader-authoring`: `shader_registry` (`-shader-aot`).
- `server`: forwards `server` to `acacia-render`. `native-scripts`: `Camera3D`/`MaterialOverrides`/`RuntimeMesh` script calls (`acacia/script`).
- `navigation-3d`: node-mesh `NavMeshSource3D` extraction (weakly enabled by `acacia-navigation3d`).

## Testing

- `src/tests/` mirrors modules (`acacia-gpu-test-support`, `acacia-tracing-test-support`,
  `ScriptHarness`); `-shader-aot` tests deformation kernels; `tests/integration/` covers LOD,
  cull parity, indirect fallback, `shader_registry`; `benches/frame_preparation.rs` benchmarks prep.
- Steps: `breadth.acacia-render3d`, `.shader`, `gpu.render3d-{mesh-lightmap-uv,resources}`, `isolation.runtime-render3d-build`.

## Entry points

- `RenderPlugin3D` (`acacia-runtime`, `acacia-editor-manifest`, registering `cull_3d_entities` on `CameraRenderers`); `VARIANT_SETS` (`-shader-aot`).
- `script`: opt-in script surface re-exporting 3D camera, `ProjectionType`, `Material` (the type an `AssetRef` names a material by), `BillboardRendererError`, `MaterialOverrides` and its keys, `RuntimeMesh`, `MeshData`, `MeshRef`, `MeshKind`, `MeshFilter`, `MeshRenderer`, `InstancedMeshRenderer`, `InstanceSpace`, `InstancedMeshError`, decal and exposure types.
