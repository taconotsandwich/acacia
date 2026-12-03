# acacia-lighting2d-shader-aot

The 2D lighting package's shader group for player bakes: it names the
shaders `acacia-light2d` feeds to the GPU so a build bakes them when the
project selects `acacia-lighting2d`.

Package: `acacia-lighting2d`. Zone: tooling.

## Responsibilities

- Declares the `acacia-lighting2d` group (`SHADER_GROUPS`) over
  `acacia-light2d`'s `VARIANT_SETS`: the `light2d` composite, plain and
  with `TARGET_NEEDS_SRGB_ENCODE`, and the `shadow2d` compute pass.
- Adds that registry and group to a `ShaderRegistry` (`register`).
- Holds no runtime code.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |

## Key types

- `SHADER_GROUPS`: one `ShaderGroup`, required by the `acacia-lighting2d`
  package.

## Invariants and decisions

1. The group is selected only when `acacia-lighting2d` is in the
   project's packages, and then selects exactly `light2d` and
   `shadow2d`.
2. The crate stays out of every shipped runtime graph; the test
   `absent_from_shipped_runtime_graph` in
   `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` checks it.

## Dependencies

- `acacia-light2d` (`shader-authoring`), `acacia-shader-groups`.
- Dependents: `acacia-build`, `acacia-editor-shaders`,
  `acacia-rendering3d-shader-aot` (its scene fixture),
  `acacia-acceptance`.

## Testing

- `src/tests/`: the registry validates, bakes for wgpu and ash, emits MSL
  and SPIR-V with reflection, light records match the uploaded layout,
  and package selection.
- Steps: `breadth.acacia-lighting2d-shader-aot`.

## Entry points

- `register`, called from `crates/acacia-build/src/package_shaders.rs`
  and `crates/acacia-editor-shaders/package_shaders.rs`.
