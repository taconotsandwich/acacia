# acacia-rendering3d-shader-aot

The `acacia-rendering3d` package's shader groups for player bakes, GPU
tests of its 3D passes, and a CPU oracle for the subsurface kernel.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Registers the crate registries of the four 3D shader crates and the
  `SHADER_GROUPS` a player bake ships. Holds no runtime code.

## Layout

| Module | Responsibility |
|---|---|
| `subsurface` | An independent diffusion kernel (`reference`), `check` for a filtered signal, a prepared fixture (`prepare`, `load`) |
| `src/tests/` | Corpus bakes and emission, the light record layout, PBR shading, project shader layouts |
| `tests/integration/` | GPU scenes of the 3D passes (including `render3d_opaque_batches` parity and `render3d_view_cull` extra-camera/probe GPU culling) and the pipeline cache; `render3d_bindings/render3d/line_ribbons` runs `shaders/line/ribbon.wgsl` in a compute root and reads it back against a CPU ribbon generator, its `oracle` |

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
- Dependents: `acacia-build` and `acacia-editor-shaders` (their
  `acacia-rendering3d` feature), `acacia-acceptance`,
  `acacia-vfx-shader-aot`; `acacia-water-shader-aot` in its tests.

## Features

- `gpu-timings`: the pipeline warm-up bench, which also times line and
  trail frames, and example. `acacia-water`,
  `acacia-lighting2d`: the water and sprite scenes of the GPU tests.

## Testing

- Steps: `breadth.acacia-rendering3d-shader-aot`, `gpu.motion-vectors`,
  `gpu.motion-vectors-sprites`, `gpu.temporal-aa`, `gpu.temporal-views`,
  `gpu.auto-exposure`, `gpu.volumetric-fog`, `gpu.volumetric-fog-builds`,
  `gpu.motion-blur`, `gpu.static-instances`, `gpu.render3d-lights`,
  `gpu.pipeline-cache`, `formal.reachability.benchmark-workloads`.

## Entry points

- `register`, called by `acacia-build` and `acacia-editor-shaders`;
  `subsurface`, used by an `acacia-acceptance` subsurface test.
