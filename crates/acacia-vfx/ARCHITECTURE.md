# acacia-vfx

The particle engine: the `ParticleEffect` asset, one simulation that runs
on the CPU and the GPU in 2D and 3D, and the pass that draws both.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Owns the effect document, its validation, its loader and its compiled form, and the
  simulation, GPU executor and render pass that run it.
- Defines no concrete component. `acacia-particles3d` and `acacia-particles2d` invoke
  `define_particle_system!` and `define_particle_system_handle!`, register their views, GPU
  executors and node descriptors through `engine::component_kit`, and supply a
  `CollisionProvider` over physics.
- Depends on no 2D or 3D renderer, no physics crate and no scripting crate. The C ABI lives in
  `acacia-rendering-ffi` (`particle_system`) and the `acacia-particles2d-ffi` and
  `acacia-particles3d-ffi` crates.

## Layout

| Module | Responsibility |
|---|---|
| `effect`, `value`, `parameters` | The `ParticleEffect` document: sections, varying values (`ParticleValue`, `ParticleColor`), named parameters (`ParameterValue`, keyed by `ParticleParameter`; colours are linear RGBA), `ParticleParameterOverrides` and the `ParticleParameters`/`ParticleParametersMut` views; `src/effect/schema.rs` reads and writes documents |
| `error` | `ParticleSystemError` and the checks a setter and the C ABI share |
| `validate` | `validate_effect` and `validate_effect_for`; `src/validate/capability.rs` holds `CAPABILITIES` and `ValidationTarget` |
| `loader` | `ParticleEffectLoader` and `VfxMeshDependencies`: decode the importer's binary value, resolve texture, sub-emitter and (when `VfxMeshSource` is present) render and shape mesh dependencies, refuse an effect with errors |
| `compiled` | `CompiledEffect`, what both backends run: curve tables (`lut`), ops in authored order (`ops`), shapes, values, buffer layout; `CompiledEffectCache` |
| `emitter` | `define_particle_system!`, `define_particle_system_handle!` (an enum borrowing either backend's component, forwarding what both share), `ParticleSystemComponent`, `EmitterCore`, the playback state machine, controls, particle access; `src/emitter/system.rs` holds every component method once |
| `buffer`, `space`, `random`, `kill`, `budget`, `lod` | SoA `ParticleBuffer<V>` over `ParticleVec` (its `Rotation` and `Spin` per dimension); `SimVec` (how particles and emitters turn, and shapes, per dimension); counter-based random; swap-remove death; `VfxBudget` and `CullingConfig`; `LodConfig` spawn scaling |
| `simulate` | `drive_emitter` and the `StepRunner` the backends implement, the CPU step, `simulate_particle_system`, budget accounting, frustum culling |
| `sub_emitter`, `events` | Child effects released on parent particle events; event configs, `CollisionProvider`, publishing to the engine event queue |
| `gpu` | The device-free GPU half: `GpuFramePlan` and `GpuRunner`, the `GpuProgram` encoding, `ParticlePool` sizing, `decide_admission` |
| `render_gpu` | The GPU executor: slots, pipelines, uploads, encoding, CPU-simulated particle packing/upload (`cpu`), the draw sort (`particle_sort.wgsl` writes the keys, `acacia-render`'s `KeyedSort` orders them), depth collision, alive-count readback, `read_gpu_pool` |
| `render` | `AcaciaVfxBillboardFeature` and its pass, `VfxRenderResources`, textures, `VfxViewRegistry`, shared `draw_gpu.wgsl` pipelines and draw order |
| `geometry`, `mesh_source` | Mesh vertex layout (`VfxGeometryVertex`); mesh surface sampling and its GPU triangle layout |
| `node_descriptors`, `plugin` | Node-file descriptors for the four component keys; `VfxPlugin`, `VfxRenderPlugin`, `build_particle_plugin` (enables `VfxMeshDependencies` when `VfxMeshSource` is installed) and the system sets |
| `shader_registry` | `SHADER_VARIANT_SETS` for the offline shader compiler; built with `shader-authoring` or in tests |
| `authoring`, `ui` | `<acacia-vfx>` authoring data and its mounted UI extension |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `CompiledEffect`: a `ParticleEffect` lowered once per asset revision
  and shared through `CompiledEffectCache`. Both backends run it, which
  is what makes them agree.
- `ParticleSystemComponent`: what a component exposes (`Vec`, `Events`, `BACKEND`, authored
  fields, an `EmitterCore`). `define_particle_system!` implements it and forwards each public
  method to `src/emitter/system.rs`, so a component crate holds no simulation logic.
- `EmitterCore<V, E>`: an emitter's runtime state: particles, timeline,
  queued emits and seeks, sub-emitters, events, the next `GpuFramePlan`.
- `Particle<V, R, S>` and `ParticleEmitParams<V, R, S>`: the script-facing particle record and
  emit overrides, generic over the position, rotation and angular-velocity types with no engine
  bound, so scripts see only the maths types of `acacia-core`. Inside the crate `ParticleOf<V>` and `EmitParamsOf<V>`
  fill `R` and `S` from `ParticleVec`.

## Flow

1. `Update`: `vfx_budget_begin_frame` (`ParticleBudgetReset`), then `vfx_budget_account` per
   component (`ParticleBudgetAccount`), then each particle crate's simulate systems
   (`PARTICLE_SIMULATE_SET`), which call `simulate_particle_system`: resolve the effect through
   the `AssetServer`, fetch its `CompiledEffect`, apply LOD and culling, run `drive_emitter`.
   That owns the timeline (start, prewarm, seek, step, finish) for both backends: `CpuRunner`
   steps the particles in place, `GpuRunner` records each step into the emitter's `GpuFramePlan`.
2. `PreRender`: `prepare_gpu_particles_system` admits GPU emitters under the memory budget,
   uploads changed programs, curves and spawn records, uploads CPU-simulated emitters' particle
   lanes (`Particle`, 144 B) and trail histories, encodes GPU simulation steps, sub-emitters and
   the draw-order sort across both backends (recording `vfx_gpu_simulate` and `vfx_gpu_sort`
   timestamps via `acacia_render::engine::profile_gpu_submission`), and publishes a `GpuDrawList`.
3. Render: the output preparer of `acacia::vfx_billboard` stages each
   registered view's pools from `GpuDrawList`; `AcaciaVfxBillboardFeature`
   draws both CPU-simulated and GPU-simulated emitters in one ordered
   indirect loop (`draw_gpu.wgsl`), cropping view projections and `vfx_output_depth` UVs to `OutputUpscale` when writing the graph output. Depth collision runs in the render
   graph once scene depth exists.
4. On native targets a worker thread reads GPU live counts back a few
   frames later; a finishing GPU emitter finishes from them.

## Invariants and decisions

1. One program, two backends. `GpuProgram` is laid out exactly like its
   twin in `shaders/vfx/particle_common.wgsl`, which ports the
   counter-based random (`random`); the GPU samples the same 64-tap curve
   tables (`src/compiled/lut.rs`) and draws seeds from a device-side spawn
   counter. A change on one side is made on both.
2. The component type is the backend; nothing falls back. A feature the
   backend or dimension does not run is an error from
   `validate_effect_for`, a build failure in `acacia-build`
   (`particle_validation`) and a one-time warning at runtime. A GPU
   emitter over the memory budget reclaims the warm pool, shrinks or waits
   (`decide_admission`); it never moves to the CPU.
3. The budget throttles spawns and never kills particles. The set order
   reset, account, simulate counts every live particle before any spawn.
4. One kernel set runs every effect by interpreting its encoded program,
   so content adds no shader variants. Every kernel binds at most four
   storage buffers, the downlevel `maxStorageBuffersPerShaderStage`.
5. Pipelines come from the baked `ShaderLibrary`; shader sources compile
   in only with `shader-authoring` or in tests, from the copies `build.rs`
   minifies out of `shaders/`. Without a `GpuDevice`, an `AcaciaRenderer`
   or the baked kernels the render and GPU systems do nothing, so
   `VfxRenderPlugin` is safe in headless builds.
6. Components serialize only authored fields, through the `...Authored`
   shadow; `EmitterCore` is rebuilt at runtime. Sub-emitters never write
   the child asset and stop at one level (`SUB_EMITTER_CHAIN_LIMIT`).
7. Documents require a schema field matching `CURRENT_SCHEMA`. The
   loader refuses both unknown keys and effects with validation errors.
8. The crate root is the supported API; `engine` holds engine plumbing
   that changes with its callers.
9. `authoring`, `shader-authoring` and `ui-authoring` are tooling features
   no game-linked edge turns on (`edge-feature-purity`).
10. A 3D particle turns by a unit quaternion and spins about each axis of its own frame; a 2D
    particle turns by an angle and spins at a rate. An authored angle or rate turns a 3D particle
    about its `+Y`, the axis a billboard rolls and a mesh yaws about. The GPU keeps either in four
    rotation and three angular-velocity lanes (2D in `x`), and draws read `PROGRAM_PLANAR` to
    tell them apart. Custom data has its own lane, apart from the texture-sheet frame; scripts
    write it and the simulation never does.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`, `acacia-binary`, `acacia-node`,
  `acacia-api-desc`, `acacia-value`, `acacia-curve`, `acacia-events`; `acacia-render`,
  `acacia-gpu`, `acacia-rhi`, `acacia-shader` and `acacia-image` to draw; `acacia-wgsl-minify`
  to build. `ui` adds `acacia-ui-*` and `acacia-window`.
- Dependents: the particle crates and their `-ffi` crates, `acacia-rendering-ffi`,
  `acacia-rendering-import`, `acacia-vfx-shader-aot`, `acacia-build`, `acacia-runtime`,
  `acacia` (which re-exports the root) and `acacia-dev-docs`.

## Testing

- `src/tests/` mirrors the modules; `src/tests/support` defines test components with
  `define_particle_system!` and a handle over them with `define_particle_system_handle!`;
  `src/tests/authored_ledger` requires one consumer claim per authored field. The sub-emitter
  chain tests read warnings through a global `tracing` subscriber installed once. Only the
  `gpu::buffers` and `render_gpu` dispatch tests need a device.
- `tests/integration/`: `capabilities` checks `CAPABILITIES` against the
  validator; `example_effects` checks each
  `tests/fixtures/effects/*.acaciadata` against its `# targets:` and
  `# rejects:` lines.
- Steps: `breadth.acacia-vfx` (needs a GPU adapter), `gpu.vfx-buffer-pool`,
  `gpu.vfx-dispatch`, `isolation.vfx-featureless-build`. The shader AOT crate
  bakes the kernels and runs their parity with the CPU backend:
  `gpu.particle-parity`, `gpu.particle-parity-2d`, `gpu.vfx-depth-collision`.

## Entry points

- `VfxPlugin`, `VfxRenderPlugin` (`build_particle_plugin`, `build_particle_render_plugin`).
- `engine::component_kit` hooks (`register_vfx_view`, `register_gpu_particle_system`, `register_particle_system_descriptor`), `SHADER_VARIANT_SETS`, `ui`.
- `script`: opt-in script surface re-exporting `ParticleEffect`, parameter and particle state enums.
