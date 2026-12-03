# acacia-lighting2d-ffi

The C ABI that C# scripts use for 2D lighting: `extern "C"` exports that
read and write the `acacia-light2d` light components and shadow-caster
polygons.

Package: `acacia-lighting2d`. Zone: runtime.

## Responsibilities

- Exports `acacia_light2d_get` and `acacia_light2d_set`, which move any
  of the three 2D lights through one `FfiLight2D` record, and
  `acacia_shadow_caster2d_get`, `acacia_shadow_caster2d_set` and
  `acacia_shadow_caster2d_clear` for `ShadowCaster2D` vertices.
- Registers the deferred `Lighting2dCommand` and the component probe for
  the four components.
- Owns the descriptor `api/lighting2d.toml`, from which `acacia-bindgen`
  writes the C header, the managed P/Invokes and the retention table.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Exports and the `domain_ffi_exports!` table |
| `types` | `FfiLight2D` and its `FfiLightType2D` tag |
| `component`, `shadow_caster` | The light and caster exports, validation and writes |
| `commands`, `overlays` | `Lighting2dCommand` and its apply; read-your-writes overlays |
| `component_probe`, `registration` | Component existence by kind; `register` |
| `api/lighting2d.toml` | The `lighting2d` descriptor domain that `acacia-bindgen` reads (`API_SOURCE_DIRS`) |

## Key types

- `FfiLight2D`: a 36-byte record of the light tag, linear colour,
  intensity, the point light's radius and falloff, and the directional
  light's direction. The managed copy is hand-written
  (`dotnet/Acacia/Engine/Lighting2D/FfiLight2D.cs`).
- `Lighting2dCommand`: a light or caster write buffered during a
  deferred script callback.

## Invariants and decisions

1. A light write validates before it is stored or buffered: a known
   tag, colour channels in `0..=1`, a non-negative intensity, a positive
   point radius and falloff, and a finite, non-zero direction. The
   buffered command checks again when it applies.
2. In a deferred callback a write records an overlay, so a later read in
   the same callback sees it, and applies at the flush.
3. `acacia_shadow_caster2d_get` with no buffer returns the vertex count;
   it returns `usize::MAX` on error, with the reason as the last error.

## Dependencies

- `acacia-light2d`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`; `acacia-ffi-abi` on Windows MSVC.
- Dependent: `acacia-script-cs`.

## Testing

- `src/tests/` drives the exports inside `enter_world`: light and caster
  round trips, validation, deferred overlays, null buffers, the probe,
  and the record layout. `Light2DLayoutTests` checks the managed size.
- Steps: `breadth.acacia-lighting2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from `api/lighting2d.toml`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-script-cs/src/package_ffi.rs`
  under the `acacia-lighting2d` feature.
