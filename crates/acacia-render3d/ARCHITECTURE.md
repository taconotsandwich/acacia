# acacia-render3d

The 3D render domain above `acacia-render`: authored 3D components and
descriptors, camera selection and exposure, CPU culling and LOD selection,
the per-frame instance buffer, GPU mesh upload, GPU culling and indirect
draws, and GPU deformation (skinning, morph targets, surface frames).

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `Camera3D`, `MeshFilter3D`, `MeshRenderer3D`, `SkinnedMeshRenderer3D`,
  `BillboardRenderer`, `Decal`, `Skybox`, LOD components, and
  `acacia.render3d.*` node descriptors.
- Picks the active camera, culls renderers against its frustum, selects LOD
  levels and extracts visible instances for draw passes.
- Uploads meshes as `acacia-mesh`'s `SurfaceVertex` stream and evicts
  unreferenced ones; holds camera exposure (`ExposureSettings`,
  `CameraExposure`, `AutomaticExposure` and its zone override).
- Provides GPU cull and indirect-draw features, resident static instance
  batches, and the compute deformer (morphs and skinning for skinned
  renderers, morphs of static meshes, position streams such as cloth, and
  rebuilt normals and tangents).
- Draws no materials, lights or post effects (`acacia-material`,
  `acacia-light3d`, `acacia-post`).

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `RenderPlugin3D`: installs the render core, `LightPlugin3D`, components, resources and PreRender systems |
| `camera3d`, `camera_lens`, `camera_effects`, `camera_serde` | `Camera3D` and `Projection`, viewports, `CameraOverlayStack`, `CameraLens`, `CameraEffects`, the camera descriptor |
| `camera_selection3d` | `main_camera3d`, `render_camera3d`, `ExclusiveCamera3D`, `CaptureCamera3D`, the active frustum |
| `exposure` | `ExposureSettings`, `CameraExposure`, `AutomaticExposure`, `adapt_automatic_exposure`; `ExposureOverride` for zones |
| `components`, `decal`, `skybox`, `node_descriptors`, `mesh_filter_serde`, `mesh_renderer_serde` | Authored render components and their descriptors |
| `systems`, `visibility` | `sync_referenced_mesh_assets`, `frustum_cull_system`, `VisibilityBitset3D`, `render_bounding_sphere` |
| `lod` | `LodIndex`, `LodCrossfade`, `LodConfig`, `lod_bridge_system`, `lod_select_system`, `lod_screen_size` |
| `instance_buffer`, `static_instances` | `InstanceData` and the per-frame `InstanceBuffer`; `StaticInstanceBatches` kept resident across frames |
| `gpu_mesh` | `GpuMesh`, `MeshGpuStore`, `MeshVertexOverrideStore` |
| `gpu_cull`, `indirect` | `GpuCullFeature` (`MultiBatchCull`, `TwoPhaseCull`); `IndirectDrawFeature` and `dispatch_indirect_draws` |
| `skinned_mesh` | `SkinnedMeshRenderer3D`, `SkinnedMeshDeformFeature`, `SkinnedMeshGpuStore`; `morph` (`MorphTargetSet`), `inputs`, `shared`, `static_morph`, `position_stream`, `topology`, `pipeline` |
| `environment_passes`, `global_illumination`, `volumetric_medium` | `EnvironmentPasses` the environment hands the sky feature; `GlobalIllumination`; `VolumetricMedium` |
| `shader_registry` | `VARIANT_SETS`: `gpu_cull`, `skinned_deform` and `skinned_surface_frame` (with `shader-authoring`) |

## Key types

- `Camera3D`: projection, viewport, target, priority, lens, shutter, ISO,
  exposure and `CameraEffects`.
- `MeshFilter3D` and `MeshRenderer3D`: mesh handle with LOD meshes;
  material, sort layer and order, shadow casting, `GlobalIllumination`.
- `InstanceBuffer`: visible instances, crossfading ones last for one
  LOD-crossfade slice. `MeshGpuStore`: GPU meshes uploaded on first use.
- `GpuCullFeature`: compute frustum and Hi-Z culling into compacted
  indices and indirect arguments.
- `MorphTargetSet`: morph targets behind `MorphTargetSource`, with per-target
  delta extents; a renderer names only its active `MorphWeight`s.
- `SkinnedMeshGpuStore`: persistent GPU vertex output for skinned renderers
  (`prepare`), static morphs (`prepare_static_morph`) and position streams
  (`prepare_position_stream`), sharing per-asset morph deltas, mesh
  adjacency and static bind-pose vertices.

## Flow

1. PreRender: `SyncMeshAssets` swaps node-loaded mesh ids for loaded
   handles. After it, `UpdateCameraAspect`, `PropagateTransforms` and
   `PrepareZones`, `FrustumCull` fills `VisibilityBitset3D` for the main
   camera.
2. `LodBridge` fills `lod_meshes` from the loaded base mesh, then
   `LodSelect` writes `LodIndex` and `LodCrossfade`, then
   `ExtractInstanceBuffer` gathers visible instances.
3. `UploadStaticInstances` and `EvictMeshGpu` run in the same phase; the
   draw passes of `acacia-material` read the results.
4. Render: `SkinnedMeshDeformFeature` takes queued dispatches.
   `skinned_mesh_deform` morphs and skins; `mesh_surface_frame` then
   rebuilds normals and tangents, writing `SKINNED_DEFORMATION_READY`.

## Invariants and decisions

1. `RenderPlugin3D` builds once: a second add returns early. Every mesh
   uploads as one interleaved `SurfaceVertex` stream (lightmap UVs
   included); asset events invalidate uploads, and every 30 frames
   unreferenced meshes are freed.
2. CPU culling, LOD, instance extraction and draws share
   `render_bounding_sphere`; deformed meshes with non-finite bounds are
   never culled. The boundary from LOD level `L` to `L + 1` is the primary
   mesh's `lods[L].screen_threshold` times the viewport height (drawn by
   `MeshFilter3D::lod_mesh(L)`), falling back to geometric
   `LOD0_SCREEN_THRESHOLD` halved by `LOD_CROSSOVER_RATIO` per level, with
   `LodConfig` hysteresis and `LodCrossfade`. Without a frame target,
   selection is skipped.
3. The main camera is the highest-priority enabled base camera
   `ExclusiveCamera3D` admits (ties to lower entity index). GPU culling is
   single-phase against prior-frame Hi-Z unless `TwoPhaseCull` is set;
   `CullParams` matches `shaders/cull/gpu_cull.wgsl`. Indirect draws use
   multi-draw when supported and fall back to per-batch
   `draw_indexed_indirect`. Static batches bind as group 2.
4. Passes reading skinned vertices depend on `SKINNED_DEFORMATION_READY`
   (`depend_on_skinned_deformation`). Deformation outputs persist across
   frames and dispatch only on input changes. Morph deltas sum from zero
   in active-weight order, then skin; morph bounds add per-target weighted
   extents to the base box (exact for one target at non-negative weight,
   never smaller otherwise). Static morphs keep one output buffer in
   `MeshVertexOverrideStore`; the surface-frame kernel rebuilds normals for
   position-only meshes and position streams, and tangents past authored
   ones like `acacia-mesh`.
5. `dependency_contract` keeps the crate out of `acacia-zone`,
   `acacia-zone-editor`, `acacia-editor`, `acacia-editor-host` and
   `acacia-editor-app`. `shader-authoring` stays off on game-linked edges
   (`edge-feature-purity`). Forbids `unsafe`.

## Dependencies

- `acacia-render`, `acacia-node`, `acacia-zone` (`dimension-3d`),
  `acacia-light3d`, `acacia-mesh`, `acacia-gpu`, `acacia-rhi`,
  `acacia-shader`, `acacia-loader`, `acacia-ecs`, `acacia-app`,
  `acacia-core`, `acacia-binary`, `acacia-api-desc`, `acacia-derive`,
  `glam`, `bytemuck`, `serde`, `tracing`; `acacia-wgsl-minify` to build.
- Dependents: `acacia-material`, `acacia-post` (`post3d`),
  `acacia-runtime`, `acacia`, `acacia-world-hydrate`, `acacia-lightbake`,
  `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`,
  `acacia-rendering-editor`, `acacia-editor-manifest`, the animation,
  cloth, particle, line, terrain, tilemap, environment and tween crates,
  `acacia-build`, `acacia-acceptance`, and the rendering3d, tilemap and
  vfx `-shader-aot` crates.

## Features

- `authoring`: dimensioned display names in node descriptors (on in
  build, bake, runtime, editor-manifest, acceptance).
- `shader-authoring`: compiles `shader_registry` (`-shader-aot`,
  `acacia-acceptance`). `server`: forwards `server` to `acacia-render` and
  `acacia-light3d` (`acacia-runtime/server`).

## Testing

- `src/tests/` mirrors modules (`acacia-gpu-test-support` for GPU tests);
  `acacia-rendering3d-shader-aot` (`mesh_deform`, `cloth_output`) tests
  deformation kernels against CPU maths.
- `tests/integration/`: LOD thresholds and hysteresis, `lod_screen_size`
  proptest, instance extraction, cull parity, zero-instance culling,
  indirect fallback, `shader_registry` (`shader-authoring`).
- `benches/frame_preparation.rs`: skinning and morph input preparation.
- Steps: `breadth.acacia-render3d`, `breadth.acacia-render3d.shader`,
  `gpu.render3d-mesh-lightmap-uv`, `isolation.runtime-render3d-build`.

## Entry points

- `RenderPlugin3D`, added by `acacia-runtime` when the
  `acacia-rendering3d` package is on, and by `acacia-editor-manifest`.
- `VARIANT_SETS`, registered by `acacia-rendering3d-shader-aot`.
