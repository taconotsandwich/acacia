# acacia-light2d-ffi

The C ABI that C# scripts use for 2D lighting: `extern "C"` exports that
read and write the `acacia-light2d` light components and shadow-caster
polygons.

Package: `acacia-lighting2d`. Zone: runtime.

## Responsibilities

- Exports one get and set pair per 2D light, `acacia_point_light2d_*`,
  `acacia_directional_light2d_*` and `acacia_ambient_light_*`, each with
  its own record, and `acacia_shadow_caster_get`,
  `acacia_shadow_caster_set` and `acacia_shadow_caster_clear` for
  `ShadowCaster` vertices.
- Registers the deferred `Lighting2dCommand` and the component probe for
  the four components.
- Owns the descriptor `api/lighting2d.toml`, from which `acacia-bindgen`
  writes the records, the C header, the managed P/Invokes and structs and
  the retention table.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Exports and the `domain_ffi_exports!` table |
| `ffi_types` | Includes `src/ffi_types_light2d.rs`, written by `acacia-bindgen` |
| `component`, `shadow_caster` | The light and caster exports, decode and writes |
| `commands`, `overlays` | `Lighting2dCommand` (caster shapes) and its apply; the caster read-your-writes overlay |
| `component_probe`, `registration` | Component existence by kind; `register` |
| `api/lighting2d.toml` | The `lighting2d` descriptor domain that `acacia-bindgen` reads (`API_SOURCE_DIRS`) |

## Key types

- `FfiPointLight2D`, `FfiDirectionalLight2D`, `FfiAmbientLight`: one
  record per light, of linear colour, intensity and the light's own
  fields. Generated, as is the managed copy.
- `Lighting2dCommand`: a caster write buffered during a deferred script
  callback.

## Invariants and decisions

1. A light set writes through `checked_write::write_component` with the
   `acacia_light2d::engine` check and apply of its kind: colour channels
   in `0..=1`, a non-negative intensity, a positive point radius and
   falloff, and a finite, non-zero direction.
2. A set replaces a component the entity already has. On an entity
   without it, the set fails with `ComponentNotFound` and adds nothing,
   immediately or deferred.
3. In a deferred callback a write records an overlay under its own key,
   so a later read in the same callback sees it, and applies at the
   flush.
4. `acacia_shadow_caster_get` with no buffer returns the vertex count;
   it returns `usize::MAX` on error, with the reason as the last error.

## Dependencies

- `acacia-light2d`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/` drives the exports inside `enter_world`: light and caster
  round trips, one kind beside another, sets without the component,
  validation, deferred overlays, null buffers and the probe.
- Steps: `breadth.acacia-light2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from `api/lighting2d.toml`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-lighting2d` feature.
