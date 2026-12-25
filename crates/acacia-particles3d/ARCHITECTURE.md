# acacia-particles3d

The 3D particle components, `CpuParticleSystem3D` and
`GpuParticleSystem3D`, and the 3D glue that runs them on the shared
particle engine in `acacia-vfx`: camera, transform, mesh and physics
access.

Package: `acacia-particles3d`. Zone: runtime.

## Responsibilities

- Declares the two 3D components with `define_particle_system!`, the
  `ParticleSystem3D` handle over either with
  `define_particle_system_handle!`, and their death, collision and
  finished events with `define_particle_events!`.
- With `native-scripts`, `ParticleSystem3D::of` finds a node's system
  of either backend through a Rust script's `ScriptCtx`, the twin of C#
  `ParticleSystem3D.Of`. It reads the two components by name through
  the context, so it runs the same in the host and in a plugin image.
- Supplies what `acacia-vfx` leaves to a dimension: the emitter transform,
  the camera for LOD, culling and drawing, mesh geometry and surface
  samples, and a `CollisionProvider` over `PhysicsWorld3D`.
- Holds no simulation, GPU or render logic; the effect document, both
  backends and the draw pass are described in
  `crates/acacia-vfx/ARCHITECTURE.md`.

## Layout

| Module | Responsibility |
|---|---|
| `components` | The two components, the `ParticleSystem3D` handle and its `of` lookup, `Particle3D`, `ParticleEmitParams3D`, the GPU executor registration and the node descriptors (`register_particle_system_3d_descriptors`) |
| `events` | `ParticleDeathEvent3D`, `ParticleCollisionEvent3D`, `ParticleSystemFinishedEvent3D` and the `ParticleEvents3D` bundle |
| `simulate` | `particle_simulate_3d`, the `Update` system run once per component type |
| `culling` | `CameraView3D` and `emitter_lod_inputs_3d`: distance and frustum test against one camera |
| `view` | The `VfxViewDescriptor` for the draw pass: camera position, facing, culling mask, depth view-projection and view uniform |
| `mesh` | `SOURCE`, the `VfxMeshSource` that turns a `Mesh` into instanced geometry (`build_mesh_geometry`) and surface samples |
| `shape` | `MeshSampleData`: area-weighted triangle picking for `MeshSurface` emitter shapes, on the CPU and as `MeshTriangleGpu` records |
| `providers` | `PhysicsCollisionProvider3D`, a ray query per particle step; built with `physics-3d` |
| `plugin` | `ParticlePlugin3D` and `ParticleRenderPlugin3D` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `CpuParticleSystem3D`, `GpuParticleSystem3D`: the same authored fields
  and controls over a `Vec3` particle and a `Quat` rotation; the type is
  the backend. The CPU one exposes its particles to game code, the GPU
  one keeps them on the device.
- `ParticlePlugin3D`: the simulation half; `ParticleRenderPlugin3D`: the
  draw half. They are separate so a `server` build of `acacia-runtime`
  and the editor manifest add only the first.

## Flow

1. `ParticlePlugin3D` calls `build_particle_plugin`, which registers both
   components, their events, the budget systems and `VfxPlugin`, and enables
   render and shape mesh load dependencies because `setup_world` registers
   the GPU executor, the view and `SOURCE` (`VfxMeshSource`).
2. Each frame `particle_simulate_3d` runs for each component type in
   `PARTICLE_SIMULATE_SET`. It picks the highest-priority `Camera3D`
   admitted by `ExclusiveCamera3D`, reads the emitter's
   `WorldTransform3D`, resolves mesh-surface samples through
   `MeshSampleDataCache`, and calls `simulate_particle_system`.
3. `ParticleRenderPlugin3D` registers the view and `VfxRenderPlugin`;
   the draw pass asks the view for the camera through `main_camera_3d`.

## Invariants and decisions

1. The culling camera is chosen by the same rule as
   `acacia_render3d::frustum_cull_system`, so an emitter is culled
   against the camera that culls meshes. With no camera every emitter
   simulates at full LOD and is never culled.
2. Both backends pick the surface triangle and point from the same hashed
   draws, so a particle lands on the same spot on either. A mesh still
   loading yields no samples and the emitter spawns at its point.
3. `build_mesh_geometry` never trusts an index past the vertex count: such
   a mesh draws as a sequential list, cut to whole triangles.
4. The view masks every particle while a `Camera2D` is rendering, so 3D
   emitters stay out of 2D camera jobs.
5. Without `physics-3d` particles simulate with collision off.

## Dependencies

- `acacia-vfx` (no default features) for the engine and
  `engine::component_kit`; `acacia-render3d` and `acacia-render` for
  cameras; `acacia-mesh`, `acacia-loader`, `acacia-node`,
  `acacia-api-desc`, `acacia-ecs`, `acacia-app`, `acacia-core`.
  `serde` serves the derives inside `define_particle_system!`.
- `physics-3d` adds `acacia-physics3d`.
- `native-scripts` adds `acacia-script-host` for `ScriptCtx`.
- Dependents: `acacia-particles3d-ffi`, `acacia` (re-exports the root),
  `acacia-runtime`, `acacia-build` (`particle_validation`, descriptors),
  `acacia-editor-manifest`, `acacia-vfx-shader-aot`.

## Features

- `physics-3d`: particle collision against `PhysicsWorld3D`; turned on
  by the `acacia-physics3d` feature of `acacia` and `acacia-runtime`
  and `editor-package-acacia-physics3d` of `acacia-editor-manifest`.
- `authoring`: forwards to `acacia-vfx` and `acacia-node`; turned on by
  `acacia-editor-manifest`.
- `native-scripts`: `ParticleSystem3D::of`; turned on by the `script`
  feature of `acacia`.

## Testing

- `src/tests/` per module: plugin registration (including render and shape
  mesh dependencies when loading effects through `AssetServer`), node
  descriptors and their round trip, mesh geometry and surface sampling, and
  `simulate` (`culling`, `finished`, `mesh`, `sync`).
  `src/tests/node_descriptors/lookup.rs` runs `of` in a `ScriptHarness`;
  the crate's dev-dependency on itself turns on `native-scripts`.
- `tests/integration/api_surface.rs` pins every root item and the emitter
  control signatures at compile time.
- `benches/particle_draw_prep.rs` (`benches/support/particle_scene.rs`)
  measures render-only particle draw preparation on a 3D-only scene
  (`particle-draw-prep` in `benchmarks.toml`).
- Steps: `breadth.acacia-particles3d`. GPU parity runs in
  `acacia-vfx-shader-aot` (`gpu.particle-parity`,
  `gpu.vfx-depth-collision`), and the storage-buffer contract runs in
  `acacia-render-integration` (`gpu.render-integration`).

## Entry points

- `ParticlePlugin3D`, added by `acacia-runtime` (`add_media_plugins`) and
  `acacia-editor-manifest`; `ParticleRenderPlugin3D`, added by the
  runtime's render plugins.
- `engine::register_particle_system_3d_descriptors`, called by
  `acacia-build`; `engine::read_gpu_particles` for the GPU tests.
- `script`: opt-in script surface re-exporting 3D CPU/GPU particle system components and events.
