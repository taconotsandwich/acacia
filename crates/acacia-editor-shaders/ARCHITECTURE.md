# acacia-editor-shaders

The shader library the editor's renderers draw with: baked once by this
crate's build script for the engine packages the editor build enables,
then embedded and decoded on demand.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Bakes every shader group of the enabled packages into one
  `ShaderLibrary` at build time and embeds it.
- Exposes it through `editor_shader_library`. Compiles no shader at run
  time.

## Layout

| Module | Responsibility |
|---|---|
| `build.rs` | `bake_editor_shader_library`: registers the package shaders, bakes, writes `editor-shaders.acsl` to `OUT_DIR` |
| `package_shaders.rs` | `register`: calls each enabled shader AOT crate's `register` |
| `src/lib.rs` | `editor_shader_library`, decoding the embedded artifact |

## Key types

- `ShaderLibrary` (from `acacia-shader`): the baked artifact, holding
  each shader's compiled form per backend; `editor_shader_library`
  returns it in an `Arc` for the renderers to share.

## Flow

The build script asks `acacia_engine_packages::packages_enabled_by_cargo_features`
(`CargoFeatureContext::EditorShaders`) which packages this build enables,
fills a `ShaderRegistry` from the matching shader AOT crates, narrows
it with `player_shader_registries`, bakes it with `build_shader_library`
for `ShaderBackend::tool_backends_for_target_os`, and rewrites the
artifact only when its bytes change. `ACACIA_EDITOR_SHADER_LIBRARY_PATH`
points `include_bytes!` at it.

## Invariants and decisions

1. The library holds every backend the editor can present with: the
   target's native backend and wgpu, since the user picks one at launch
   and viewports and the play backend render on that device.
2. Without `acacia-rendering` the crate bakes and exports nothing.

## Dependencies

- `acacia-shader` at run time. Build: `acacia-core`,
  `acacia-engine-packages`, `acacia-shader-aot`, `acacia-shader-groups`
  and the shader AOT crates.
- Dependents: `acacia-editor-app`, `acacia-editor-host`,
  `acacia-editor-runtime`, `acacia-play-child`,
  `acacia-rendering-editor`, `acacia-acceptance`; all take it with
  `default-features = false` and forward their package features.

## Features

- One feature per engine package, generated from
  `crates/acacia-engine-packages/catalog/packages.toml`; those with
  shaders pull in their shader AOT crate. `acacia-rendering` turns on
  baking. `default` enables every package.

## Testing

- `src/tests/mod.rs` checks that every baked shader has an artifact for
  the native backend and for wgpu.
- Step: `breadth.acacia-editor-shaders`, with `acacia-rendering`, which
  the tests need; a profile without rendering leaves it out.

## Entry points

- `editor_shader_library`.
