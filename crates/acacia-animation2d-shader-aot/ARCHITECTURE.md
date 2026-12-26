# acacia-animation2d-shader-aot

The 2D animation package's skeletal shader groups for player and editor bakes,
over `acacia-animation2d`'s `skeleton2d` and `skeleton2d_lit` shader sets.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- Declares which 2D skeletal shader sets a bake adds for the
  `acacia-animation2d` package; holds no shader source and compiles nothing
  itself.
- Build-time only; it never enters a game's runtime dependency graph.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |

## Key types

- `SHADER_GROUPS`: `acacia-animation2d` (`SKELETON2D_DISPLAY_SHADER_VARIANTS`)
  and `acacia-animation2d/light2d` (`SKELETON2D_LIT_SHADER_VARIANTS`), drawn
  from `SKELETON2D_SHADER_VARIANTS`.

## Invariants and decisions

1. Selecting `acacia-animation2d` over the 2D rendering packages adds only the
   `skeleton2d` variant set; an unrelated package selects nothing.
2. The lit set (`skeleton2d_lit`) requires both `acacia-animation2d` and
   `acacia-lighting2d`, so builds without 2D lighting bake no lit skeletal MRT
   variants.
3. Variant sets come from `acacia-animation2d` built with `shader-authoring`
   and `default-features = false`, keeping authored WGSL out of runtime player
   builds.

## Dependencies

- `acacia-animation2d` (`shader-authoring`, default features off),
  `acacia-shader-groups`.
- Dependents: `acacia-build`, `acacia-editor-shaders`, and
  `acacia-render-integration` (optional package feature).

## Testing

- `src/tests/mod.rs`: validates and bakes all sets for `wgpu` and `ash`, emits
  MSL and SPIR-V with reflection, verifies light layout declarations, and
  checks package group selection invariants 1 and 2.
- Step: `breadth.acacia-animation2d-shader-aot`.

## Entry points

- `register`, called by `crates/acacia-build/src/package_shaders.rs`,
  `crates/acacia-editor-shaders/package_shaders.rs`, and
  `crates/acacia-render-integration/tests/integration/package_shaders.rs`.
