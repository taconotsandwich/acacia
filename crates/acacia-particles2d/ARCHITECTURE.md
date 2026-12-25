# acacia-particles2d

The 2D particle components, `CpuParticleSystem2D` and
`GpuParticleSystem2D`, and the 2D glue that runs them on the shared
particle engine in `acacia-vfx`: cameras, transforms, draw order and
physics access.

Package: `acacia-particles2d`. Zone: runtime.

## Responsibilities

- Declares the two 2D components with `define_particle_system!`, the
  `ParticleSystem2D` handle over either with
  `define_particle_system_handle!`, and their death, collision and
  finished events with `define_particle_events!`.
- With `native-scripts`, `ParticleSystem2D::of` finds a node's system
  of either backend through a Rust script's `ScriptCtx`, the twin of C#
  `ParticleSystem2D.Of`. It reads the two components by name through
  the context, so it runs the same in the host and in a plugin image.
- Supplies what `acacia-vfx` leaves to a dimension: the emitter transform,
  the 2D cameras for LOD, culling and drawing, back-to-front draw order,
  and a `CollisionProvider` over the 2D physics world.
- Holds no simulation, GPU or render logic; the effect document, both
  backends and the draw pass are described in
  `crates/acacia-vfx/ARCHITECTURE.md`.

## Layout

| Module | Responsibility |
|---|---|
| `components` | The two components, the `ParticleSystem2D` handle and its `of` lookup, `Particle2D`, `ParticleEmitParams2D`, the GPU executor registration and the node descriptors (`register_particle_system_2d_descriptors`) |
| `events` | `ParticleDeathEvent2D`, `ParticleCollisionEvent2D`, `ParticleSystemFinishedEvent2D` and the `ParticleEvents2D` bundle |
| `simulate` | `particle_simulate_2d`, the `Update` system run once per component type |
| `culling` | `CameraView2D` and `emitter_lod_inputs_2d`: distance and viewport tests against every admitted camera |
| `view` | The `VfxViewDescriptor` for the draw pass: camera, culling mask, output rect, view uniform and draw order |
| `providers` | `PhysicsCollisionProvider2D`, a ray query per particle step; built with `physics-2d` |
| `plugin` | `ParticlePlugin2D` and `ParticleRenderPlugin2D` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `CpuParticleSystem2D`, `GpuParticleSystem2D`: the same authored fields
  and controls over a `Vec2` particle and an `f32` rotation; the type is
  the backend. The CPU one exposes its particles to game code, the GPU
  one keeps them on the device.
- `ParticlePlugin2D`: the simulation half; `ParticleRenderPlugin2D`: the
  draw half. They are separate so a `server` build of `acacia-runtime`
  and the editor manifest add only the first.

## Flow

1. `ParticlePlugin2D` calls `build_particle_plugin`, which registers both
   components, their events, the budget systems and `VfxPlugin`;
   `setup_world` registers the GPU executor and the view.
2. Each frame `particle_simulate_2d` runs for each component type in
   `PARTICLE_SIMULATE_SET`. It builds one view per active `Camera2D`
   admitted by `ExclusiveCamera2D`, sized to the screen or to the
   camera's render texture, reads the emitter's `WorldTransform2D` and
   `RenderLayers`, and calls `simulate_particle_system`.
3. `ParticleRenderPlugin2D` registers the view and `VfxRenderPlugin`.
   During a 2D camera job the view reads that job's camera
   (`render_2d_view`) and sorts the draw order through
   `prepare_particle_draw_order`.

## Invariants and decisions

1. An emitter is tested only against cameras whose culling mask shares
   one of its layers. LOD follows the nearest such camera, and any such
   viewport keeps it visible. With no camera, or no known target size,
   nothing is culled.
2. `Rect::intersects_circle` is a closed test, so an emitter with no
   particles (radius zero) under the camera counts as visible.
3. The rotation is a scalar about `+Z`; the GPU executor passes it as a
   quaternion about `Z` and places particles at `z = 0`.
4. During a camera job that is not a 2D camera the view's mask is zero,
   so 2D emitters stay out of 3D camera jobs. The GPU executor's mask is
   the union of every 2D camera job's mask.
5. 2D has no mesh-surface sampling: the simulate system resolves no mesh.
6. Collision queries the first world of `PhysicsWorlds2D`
   (`WorldId2D(0)`); without `physics-2d` collision is off.

## Dependencies

- `acacia-vfx` (no default features) for the engine and
  `engine::component_kit`; `acacia-render2d` and `acacia-render` for
  cameras and viewports; `acacia-gpu` and `acacia-rhi` for render-texture
  sizes; `acacia-loader`, `acacia-node`, `acacia-api-desc`, `acacia-ecs`,
  `acacia-app`, `acacia-core`. `serde` serves the derives inside
  `define_particle_system!`. The benchmark uses `acacia-benchmark-support`
  and `criterion`.
- `physics-2d` adds `acacia-physics2d`.
- `native-scripts` adds `acacia-script-host` for `ScriptCtx`.
- Dependents: `acacia-particles2d-ffi`, `acacia` (re-exports the root),
  `acacia-runtime`, `acacia-build` (`particle_validation`, descriptors),
  `acacia-editor-manifest`, `acacia-vfx-shader-aot`.

## Features

- `physics-2d`: particle collision against the 2D physics world; turned
  on by the `acacia-physics2d` feature of `acacia` and `acacia-runtime`
  and `editor-package-acacia-physics2d` of `acacia-editor-manifest`.
- `authoring`: forwards to `acacia-vfx` and `acacia-node`; turned on by
  `acacia-editor-manifest`.
- `native-scripts`: `ParticleSystem2D::of`; turned on by the `script`
  feature of `acacia`.

## Testing

- `src/tests/`: plugin registration, node descriptors and their round
  trip; `simulate` covers LOD bands, culling per camera and exclusive
  camera, clocks, finished emitters (`finished`) and effects that stop
  resolving (`invalidation`).
  `src/tests/node_descriptors/lookup.rs` runs `of` in a `ScriptHarness`;
  the crate's dev-dependency on itself turns on `native-scripts`.
- `tests/integration/api_surface.rs` pins every root item and the
  emitter control signatures at compile time.
- `benches/vfx_frame.rs` (`vfx-frame` in `benchmarks.toml`) counts the
  instructions of whole frames through `ParticlePlugin2D`: one large and
  many small emitters, noise, trails, sub-emitters, effects that start and
  end, and effects that are finished or out of view. It stands for 3D CPU
  emitters too, which run the same `acacia-vfx` code. It fails when a frame
  started a thread, so its counts never depend on the number of cores.
- Steps: `breadth.acacia-particles2d`. GPU parity runs in
  `acacia-vfx-shader-aot` (`gpu.particle-parity-2d`), and the
  storage-buffer contract runs in `acacia-render-integration`
  (`gpu.render-integration`).

## Entry points

- `ParticlePlugin2D`, added by `acacia-runtime` (`add_media_plugins`) and
  `acacia-editor-manifest`; `ParticleRenderPlugin2D`, added by the
  runtime's render plugins.
- `engine::register_particle_system_2d_descriptors`, called by
  `acacia-build`; `engine::read_gpu_particles` for the GPU tests.
- `script`: opt-in script surface re-exporting 2D CPU/GPU particle system components and events.
