# acacia-render3d

The 3D render domain above the dimension-neutral `acacia-render` core: the
authored 3D components and their node descriptors, camera selection and
exposure, CPU culling and LOD selection, the persistent GPU instance table,
GPU mesh upload, GPU culling and indirect draws, and GPU skinning.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `Camera3D`, `MeshFilter3D`, `MeshRenderer3D`, `SkinnedMeshRenderer3D`,
  `BillboardRenderer`, `Decal`, `Skybox`, the LOD components, and their
  `acacia.render3d.*` node descriptors.
- Picks the camera a frame draws, culls renderers against its frustum,
  selects LOD levels and syncs instance records for the draw passes.
- Uploads meshes as `acacia-mesh`'s `SurfaceVertex` stream and evicts
  those nothing references.
- Provides the GPU cull and indirect-draw features, resident static
  instance batches, and the compute skinning and morph deformer.
- Holds camera exposure: authored `ExposureSettings`, the resolved mode,
  automatic EV100 adaptation and its zone override.
- Draws no materials, lights or post effects: `acacia-material` builds
  the passes, `acacia-light3d` the lights, `acacia-post` the post chain.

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
| `instance_table`, `instance_buffer`, `static_instances` | `InstanceTable` (`sync_instance_table`, `upload_instance_table`); `InstanceData` and `InstanceBuffer` (GPU-driven staging); `StaticInstanceBatches` |
| `gpu_mesh`, `mesh_pool` | `GpuMesh`, `MeshGpuStore`, `MeshVertexOverrideStore`; `MeshPool` persistent vertex/index pool |
| `gpu_cull`, `indirect` | `GpuCullFeature` (`MultiBatchCull`, `TwoPhaseCull`); `IndirectDrawFeature`, `CulledDraws`, `dispatch_indirect_draws` |
| `skinned_mesh` | `SkinnedMeshRenderer3D`, `SkinnedMeshDeformFeature`, `SkinnedMeshGpuStore` |
| `environment_passes`, `global_illumination`, `volumetric_medium` | `EnvironmentPasses` the environment hands the sky feature; `GlobalIllumination`; `VolumetricMedium` |
| `shader_registry` | `VARIANT_SETS`: `gpu_cull` and `skinned_deform` (with `shader-authoring`) |

## Key types

- `Camera3D`: projection, viewport, target, priority, lens, shutter, ISO,
  exposure and the `CameraEffects` it opts into.
- `MeshFilter3D` and `MeshRenderer3D`: the mesh handle with its LOD
  meshes; the material, sort layer and order, shadow casting, and
  whether it is lit by probe volumes or a lightmap (`GlobalIllumination`).
- `InstanceTable`: resident storage table of per-entity, crossfade and
  static-batch `InstanceData` records, rewriting only changed entities
  and entities settling after motion.
- `MeshGpuStore`: GPU meshes by asset id, uploaded on first use.
- `MeshPool`: persistent vertex/index buffers fed on the GPU via `SpanAllocator`.
- `GpuCullFeature`: compute frustum and Hi-Z culling into compacted indices and indirect args.

## Flow

1. PreRender: `SyncMeshAssets` swaps node-loaded mesh ids for loaded
   handles. After it, `UpdateCameraAspect`, `PropagateTransforms` and
   `PrepareZones`, `FrustumCull` fills `VisibilityBitset3D` for the main
   camera.
2. `LodBridge` fills `lod_meshes` from the loaded base mesh, `LodSelect`
   writes `LodIndex` and `LodCrossfade`, then `SyncInstanceTable` updates
   changed `InstanceTable` bounds spheres, layer masks and transforms.
3. `UploadStaticInstances` writes static batches into `InstanceTable` and
   queues uploads, `EvictMeshGpu` runs in the same phase, and
   `acacia-material` draw passes read the table.

## Invariants and decisions

1. `RenderPlugin3D` builds once: a second add returns early, so systems
   never run twice a frame.
2. Every mesh uploads as one interleaved `SurfaceVertex` stream, lightmap
   UVs included, so all 3D pipelines share one vertex layout. Asset
   events invalidate uploads; every 30 frames meshes no renderer, LOD or
   static batch references are freed.
3. CPU culling, LOD and draws share
   `render_bounding_sphere`; a deformed mesh with non-finite bounds is
   never culled rather than culled by another pose's bounds.
4. The boundary from LOD level `L` to `L + 1` is the primary mesh's
   `lods[L].screen_threshold` times the viewport height in pixels, the
   level `MeshFilter3D::lod_mesh(L)` draws. A boundary the mesh's LOD
   table does not cover is geometric (`LOD0_SCREEN_THRESHOLD` halved by
   `LOD_CROSSOVER_RATIO` per level). A `LodConfig` hysteresis band around
   each boundary holds the level, and inside it `LodCrossfade` blends
   toward the next level. Without a frame target, selection is skipped.
5. The main camera is the highest-priority enabled base camera an
   `ExclusiveCamera3D` admits; ties go to the lower entity index.
6. GPU culling is single-phase against the previous frame's Hi-Z unless
   `TwoPhaseCull` is set; multi-batch and two-phase are opt-in and leave
   the default shader unchanged. `CullParams` matches
   `shaders/cull/gpu_cull.wgsl`.
7. Indirect draws use multi-draw when supported and fall back to one
   `draw_indexed_indirect` per batch, reading the same arguments.
8. Static instance batches allocate ranges in `InstanceTable`; every 3D
   material pipeline binds the table at group 2, binding 1.
9. Passes that read skinned vertices depend on
   `SKINNED_DEFORMATION_READY` (`depend_on_skinned_deformation`).
10. `dependency_contract` keeps the crate out of `acacia-zone` and
    `acacia-zone-editor`, and away from `acacia-editor`,
    `acacia-editor-host` and `acacia-editor-app`. `shader-authoring` is
    never turned on by a game-linked edge (`edge-feature-purity`). The
    crate forbids `unsafe`.

## Dependencies

- `acacia-render` and `acacia-node` and `acacia-zone` (with
  `dimension-3d`), `acacia-light3d`, `acacia-mesh`, `acacia-gpu`,
  `acacia-rhi`, `acacia-shader`, `acacia-loader`, `acacia-ecs`,
  `acacia-app`, `acacia-core`, `acacia-binary`, `acacia-api-desc`,
  `acacia-derive`; `glam`, `bytemuck`, `serde`, `tracing`;
  `acacia-wgsl-minify` to build.
- Dependents: `acacia-material`, `acacia-post` (`post3d`),
  `acacia-runtime`, `acacia`, `acacia-world-hydrate`, `acacia-lightbake`,
  `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`,
  `acacia-rendering-editor`, `acacia-editor-manifest`, the animation,
  cloth, particle, line, terrain, tilemap, environment and tween crates,
  `acacia-build`, `acacia-acceptance`, and the rendering3d, tilemap and
  vfx `-shader-aot` crates.

## Features

- `authoring`: dimensioned display names in the node descriptors, and
  the `authoring` features of the crates it forwards to; on through the
  build, bake, runtime, editor-manifest and acceptance crates.
- `shader-authoring`: compiles `shader_registry`; on in the `-shader-aot`
  crates and `acacia-acceptance`.
- `server`: forwards the `server` feature to `acacia-render` and
  `acacia-light3d`; on through `acacia-runtime/server`.

## Testing

- `src/tests/` mirrors the modules; GPU tests take a linked device from
  `acacia-gpu-test-support`.
- `tests/integration/`: LOD thresholds and hysteresis, a `proptest` of
  `lod_screen_size` monotonicity, CPU parity of the cull, zero-instance
  culling, indirect fallback equivalence, `shader_registry`
  (`shader-authoring`).
- `benches/frame_preparation.rs`: skinning and `InstanceTable` sync.
- Steps: `breadth.acacia-render3d`, `breadth.acacia-render3d.shader`,
  `gpu.render3d-mesh-lightmap-uv`; `isolation.runtime-render3d-build`
  builds `acacia-runtime` with only this package.

## Entry points

- `RenderPlugin3D`, added by `acacia-runtime` when the
  `acacia-rendering3d` package is on, and by `acacia-editor-manifest`.
- `VARIANT_SETS`, registered by `acacia-rendering3d-shader-aot`.
