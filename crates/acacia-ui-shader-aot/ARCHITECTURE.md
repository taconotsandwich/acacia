# acacia-ui-shader-aot

The UI package's shader groups for player bakes, and the home of the UI
pixel tests that render with the production shaders.

Package: `acacia-ui`. Zone: tooling.

## Responsibilities

- Declares one `ShaderGroup`, `acacia-ui-paint`, over
  `acacia_ui_paint::shader_registry::VARIANT_SETS`, required by the
  `acacia-ui` package. Holds no shader source and no pipeline code.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |

## Key types

- `SHADER_GROUPS`: the group a bake selects when a project enables
  `acacia-ui`.

## Invariants and decisions

1. `register` pushes the variant sets into `ShaderRegistry::registries`
   and the group into its `groups`, so an offline compile and a player
   selection see the same sets.
2. Selecting `acacia-ui` bakes exactly the paint and compositing passes
   (`ui_path`, `ui_rect`, `ui_text`, `ui_shadow`, `ui_image`,
   `ui_gradient`, `ui_composite`, `ui_clip_mask`); other packages select
   none of them.

## Dependencies

- `acacia-shader-groups`, `acacia-ui-paint` (with `shader-authoring`,
  for its variant sets).
- Dependents: `acacia-build`
  (`crates/acacia-build/src/package_shaders.rs`),
  `acacia-editor-shaders` (its build script), `acacia-acceptance`, each
  behind an `acacia-ui` feature.

## Testing

- `src/tests/mod.rs`: the sets validate and bake for wgpu and ash, emit
  MSL and SPIR-V with reflection, and their light records match the
  uploaded layout; package selection picks only the UI sets.
- `tests/integration/ui_pixels/`: renders `UiDrawList` scenes and whole
  mounted documents through `acacia-ui-paint` with the baked library and
  reads pixels back: text, gradients, shadows, clips, images, `Nv12` and
  planar YUV sources, backdrop, blending, custom materials, render textures,
  world-space canvases, multiple windows and atlas growth. Each test returns
  early when `try_init_gpu` finds no adapter; `gpu.ui-pixels` sets
  `ACACIA_REQUIRE_GPU` so a missing adapter fails instead.
- Steps: `breadth.acacia-ui-shader-aot`, `gpu.ui-pixels`.

## Entry points

- `register`, called from the `package_shaders` modules of
  `acacia-build` and `acacia-editor-shaders`.
