# acacia-rendering3d-shader-aot

The `acacia-rendering3d` package's shader groups for player bakes, GPU
tests of its 3D passes and mesh deformation kernels, and a CPU oracle for
the subsurface kernel.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Registers the crate registries of the four 3D shader crates and the
  `SHADER_GROUPS` a player bake ships. Holds no runtime code.

## Layout

| Module | Responsibility |
|---|---|
| `subsurface` | An independent diffusion kernel (`reference`), `check` for a filtered signal, a prepared fixture (`prepare`, `load`, `SubsurfaceFixtureError`) |
| `src/tests/` | Corpus bakes and emission, the light record layout, PBR shading, authored surface programs and materials on the real engine passes |
| `tests/integration/` | GPU scenes of the 3D passes (including `render3d_opaque_batches` parity with its scene fixture, billboard probes and shadow culling helpers in their test submodules, `render3d_view_cull` extra-camera, probe and shadow-caster GPU culling, `render3d_transparent` per-view GPU transparent culling and back-to-front `KeyedSort` draw-order readback, and two-phase Hi-Z occlusion in `render3d_bindings/render3d/culling`), vertex-shader billboard orientation against CPU reference maths (`render3d_billboards`) and the pipeline cache; the deformation and surface-frame kernels against the CPU maths, for the base mesh and a skinned LOD level, with static morph and cloth output lifetimes (`mesh_deform`, `cloth_output`); `render3d_bindings/render3d/line_ribbons` runs `shaders/line/ribbon.wgsl` in a compute root and reads it back against a CPU ribbon generator, its `oracle` |
| `benches/` | Pipeline warmup, subsurface oracle and transparent/billboard frame-prep benchmarks |

## Key types

- `SHADER_GROUPS`: `acacia-render3d`, `acacia-light3d`, `acacia-line` and
  `acacia-material/render3d`, each required by `acacia-rendering3d`.

## Invariants and decisions

1. Every shader that declares the 3D light record reads the layout
   `prepare_lights` uploads, and deferred and forward PBR shade through
   one include.
2. `check` accepts a signal only when energy is conserved within its
   error bound and the spread matches a reference kernel that shares no
   quadrature with the production shader.
3. The crate stays out of the shipped runtime graph
   (`absent_from_shipped_runtime_graph`). It forbids `unsafe`.
4. The line ribbon expansion matches the CPU generator vertex for vertex:
   positions within 2e-3 world units and UVs within 1e-3, the GPU's
   trigonometry error, and colours exactly.

## Dependencies

- The four 3D crates (`shader-authoring`) and `acacia-shader-groups`.
- For tests, `acacia-animation3d` and `acacia-cloth` with
  `runtime-render`: the morph sync and cloth output systems that drive
  the deformation kernels.
- Dependents: `acacia-build` and `acacia-editor-shaders` (their
  `acacia-rendering3d` feature),
  `acacia-vfx-shader-aot`; `acacia-water-shader-aot` in its tests.

## Features

- `gpu-timings`: the pipeline warm-up bench, which also times line and
  trail frames, and example. `acacia-water`, `acacia-lighting2d`,
  `acacia-animation3d`, `acacia-cloth`: optional package dependencies
  gating the water, sprite, morph-deform and cloth-output GPU tests.

## Testing

- Steps: `breadth.acacia-rendering3d-shader-aot`, `gpu.motion-vectors`,
  `gpu.motion-vectors-graph`, `gpu.motion-vectors-sprites`, `gpu.temporal-aa`, `gpu.temporal-views`,
  `gpu.auto-exposure`, `gpu.volumetric-fog`, `gpu.volumetric-fog-builds`,
  `gpu.motion-blur`, `gpu.static-instances`, `gpu.render3d-lights`,
  `gpu.pipeline-cache`, `gpu.animation-morph-target` (`mesh_deform`),
  `gpu.cloth-mesh-output` (`cloth_output`),
  `formal.reachability.benchmark-workloads`.

## Entry points

- `register`, called by `acacia-build` and `acacia-editor-shaders`;
  `subsurface`, used by `acacia-render-integration` (`shader_scenes`) and
  `benches/subsurface_oracle.rs`.
