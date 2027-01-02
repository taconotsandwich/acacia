# acacia-water

Water surfaces: a wind-sea wave spectrum, the seeded wave field it
raises, height queries for gameplay, buoyancy for 3D rigid bodies, and
the surface drawn into the 3D frame.

Package: `acacia-water`. Zone: runtime.

## Responsibilities

- Holds the wave model with no ECS dependency: `WaveSpectrum`
  (JONSWAP with directional spreading), `OCEAN_CASCADES`, `WaveField`
  evaluated with a scalar radix-2 FFT, and `SurfaceWaves`, which answers
  a height and normal at a point with an error bound.
- With `runtime`: the `WaterSurface` and `Buoyancy` components, their
  node descriptors, and the `Water` resource: the surfaces advanced on
  the fixed clock and the queries scripts make against them.
- With `physics-3d`: pushes dynamic bodies that carry a `Buoyancy`.
- With `runtime-render`: the wave cascades on the GPU and the
  `acacia::water` pass that draws the surfaces into each 3D view.
- Exports its script API through `script`; `acacia-water-ffi` exports
  it to C#.

## Layout

| Module | Responsibility |
|---|---|
| `spectrum` | `WaveSpectrum`, `GRAVITY`, `deep_water_frequency` |
| `cascade` | `WaveCascade`, `OCEAN_CASCADES`, `PHYSICAL_CASCADE_COUNT`: nested tiles, each band of wave numbers in exactly one |
| `random`, `fft` | Seeded normal deviates; the radix-2 FFT over square power-of-two grids |
| `field` | `WaveField`, `WaveFrame`, `CPU_RESOLUTION`: amplitudes drawn once, evaluated at any time |
| `sample` | `SurfaceWaves`, `WaterSample`: the CPU cascades at one moment and the bound on what they leave out |
| `surface` | `WaterSurface`, `WaterKind` (`Ocean`, `Lake`), `InvalidWaterSurface` |
| `engine` | Cross-crate engine helpers, `water_place`, validation and check/apply hooks for `WaterSurface`, `Buoyancy` and `WaterKind` |
| `surfaces` | `Water` (`try_sample`, `sample_many`, `sample_many_into`), `WATER_SURFACES_SET`, `update_water_surfaces` |
| `buoyancy` | `Buoyancy`, `InvalidBuoyancy`, `MAX_BUOYANCY_RESOLUTION`, `FloatingBody`, `WaterPush` |
| `float` | `float_bodies` in `BUOYANCY_SET`; built with `physics-3d` |
| `node_descriptor` | `register_water_surface_descriptor`, `register_buoyancy_descriptor` |
| `plugin` | `WaterPlugin` |
| `gpu` | `WaterGpuFields`, `update_gpu_water`, the cascade, scene-copy and surface pipelines, `AcaciaWaterFeature`, motion vectors |
| `shader_registry` | `variant_sets`: `water_cascades`, `water_scene`, `water_surface` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `WaterSurface`: one ocean or lake whose waves follow from wind speed,
  direction, fetch, choppiness and `seed`. It rests level at the
  entity's world height; rotation and scale do not apply, and a lake
  covers only its `footprint`.
- `Water`: the world's surfaces at the fixed step being run, a resource
  scripts read. Where surfaces overlap, the one vertically nearest the
  point answers. A batch query yields one sample per position, `None`
  where no water covers it; `sample_many_into` clears the list first and
  counts the positions with water.
- `Buoyancy`: a box in the body's frame cut into columns; each column
  pushes up with the weight of the water it displaces and drags against
  it. Only a dynamic body moves.
- `WaterPlugin`.

## Flow

1. `update_water_surfaces` (`FixedUpdate`, `WATER_SURFACES_SET`) places
   every active `WaterSurface` at its `WorldTransform3D` and sets its
   waves to the start of the step. The first query over a surface in that
   step evaluates them, once for all queries.
2. With `physics-3d`, `float_bodies` runs after the water moves and the
   3D physics sync, before the physics step, and adds each column's mean
   force through the physics force buffer.
3. With `runtime-render`, `update_gpu_water` (`PreRender`, set
   `WaterGpu`, after `CollectDrawLists`) advances the GPU cascades to the
   same clock (recording `water_cascades` timestamps via
   `acacia_render::engine::profile_gpu_submission`) and adds
   `AcaciaWaterFeature` once to a 3D frame pipeline
   that has an opaque or G-buffer feature. It draws at `Transparents`,
   order 200, and is active only while there is water to draw, so the
   pipeline's feature list does not change from frame to frame.
4. The water pass copies the scene's colour and depth, then draws the
   surfaces into both, filtering direct lights by each surface's
   `RenderLayers` (defaulting to layer 0), with underwater fog below.

## Invariants and decisions

1. Gameplay sees only the first `PHYSICAL_CASCADE_COUNT` cascades,
   evaluated on the CPU, so a height query gives the same answer with or
   without a GPU and at any render quality. The GPU adds only shorter
   waves that are drawn and never queried.
2. Waves move on the fixed clock and are drawn from `seed`, and the FFT
   is a scalar loop that gives the same bits on every target, so every
   machine running the same fixed steps samples the same water.
3. A surface that raises the same waves keeps them when its position or
   optics change; only a change to its sea draws the amplitudes again.
4. The visual cascades accept a resolution of 64, 128 or 256; the
   physical ones always use `CPU_RESOLUTION`.
5. `build.rs` mirrors minified copies of the workspace shaders into
   `OUT_DIR` with `acacia-wgsl-minify`, keeping line counts so
   `acacia-shader` source spans stay valid.

## Dependencies

- Always `acacia-core`, `glam`. `runtime`: `acacia-ecs`, `acacia-app`,
  `acacia-node`, `acacia-api-desc`, `serde`, `thiserror`. `physics-3d`:
  `acacia-physics3d`. `runtime-render`: `acacia-gpu` (`compute`),
  `acacia-rhi`, `acacia-render`, `acacia-material`, `acacia-light3d`,
  `acacia-shader`, `bytemuck`, `tracing`. Build: `acacia-wgsl-minify`.
- Dependents: `acacia` (re-exported as `water`), `acacia-runtime`,
  `acacia-editor-manifest`, `acacia-build`, `acacia-water-ffi`,
  `acacia-water-shader-aot`, `acacia-rendering3d-shader-aot`,
  `acacia-render-integration`.

## Features

- `runtime`: components, surfaces, queries and plugin; used by
  `acacia-build` and `acacia-water-ffi`.
- `physics-3d`: buoyancy; turned on by the `acacia-physics3d` feature of
  `acacia` and `acacia-runtime` and by
  `editor-package-acacia-physics3d` of `acacia-editor-manifest`, so the
  water package alone links no physics.
- `runtime-render`: the GPU cascades and the water pass; turned on by
  the `acacia-water` feature of `acacia` and `acacia-runtime`.
- `authoring`: forwards to `acacia-api-desc` and `acacia-node`; turned
  on by `editor-package-acacia-water` of `acacia-editor-manifest`.
- `shader-authoring`: exposes `shader_registry`.

## Testing

- `src/tests/` per module: spectrum, cascades, random, FFT, field, sample
  error bounds, surface validation, surfaces and their queries, buoyancy,
  float, node descriptors, plugin and water motion vectors.
- `src/tests/gpu_cascades.rs`: the GPU's physical cascades match the
  CPU field.
- `src/tests/gpu/draw/` (`runtime-render`): the water pass stays in the
  pipeline and draws only while there is water.
- `benches/water_hot_paths.rs` (`runtime`): `water-hot-paths`, the counted
  cost of raising waves, moving them, asking for heights and idle frames.
- Steps: `breadth.acacia-water`, `gpu.water-cascades`,
  `formal.reachability.benchmark-workloads`. The drawn surface runs in `acacia-rendering3d-shader-aot` with its
  `acacia-water` feature (`gpu.motion-vectors`, `gpu.render3d-lights`).

## Entry points

- `WaterPlugin`, added by `acacia-runtime` when the project has the
  `acacia-water` package and by `acacia-editor-manifest`.
- `register_water_surface_descriptor` and `register_buoyancy_descriptor`,
  called by `acacia-build`.
- `Water` and `SurfaceWaves` for gameplay queries;
  `shader_registry::variant_sets` for `acacia-water-shader-aot`.
- `script`: opt-in script surface re-exporting `Water`, `WaterSurface`, `WaterSample`, `WaterKind` and `Buoyancy`.
  `acacia-runtime` lets Rust scripts read `Water` as a resource.
