# acacia-light2d-ffi

The C ABI that C# scripts use for 2D lighting: `extern "C"` exports that
read and write the `acacia-light2d` light components and shadow-caster
polygons.

Package: `acacia-lighting2d`. Zone: runtime.

## Responsibilities

- Exports one get and set pair per 2D light, `acacia_point_light2d_*`,
  `acacia_spot_light2d_*`, `acacia_directional_light2d_*` and
  `acacia_ambient_light_*`, each with its own record, and
  `acacia_shadow_caster_get_shape`, `acacia_shadow_caster_set_shape` and
  `acacia_shadow_caster_clear` for `ShadowCaster` vertices.
- Exports `acacia_light2d_last_error`: the `Light2DError` for which the
  last light set on the thread was refused, or 255.
- Registers the deferred `Lighting2dCommand` and the component probe for
  the five components.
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

- `FfiPointLight2D`, `FfiSpotLight2D`, `FfiDirectionalLight2D`,
  `FfiAmbientLight`: one record per light, of sRGB colour, intensity,
  `target_sort_layers` (`[u32; 8]` 256-bit mask, all zero when empty), and
  the light's own fields (including `dither`, `falloff_bands`,
  `casts_shadows`, `shadow_strength`, `shadow_softness`, the point and
  spot `cookie` as an `FfiTextureRef`, and spot
  `inner_angle`/`outer_angle`). Generated, as is the managed copy.
- `Lighting2dCommand`: a caster write buffered during a deferred script
  callback.

## Invariants and decisions

1. A light set builds the next light with the checked `with_*` builders of
   its kind and assigns it through
   `checked_write::write_component_with_status`. This crate holds no field
   rule: it only refuses, without setting `last_error`, the bytes no Rust
   value has, a boolean flag above 1 (`casts_shadows`) and a `cookie`
   that `acacia_core::engine::texture_ref_from_wire` reads as no texture
   reference. A refused light value fails with
   `InvalidArgument` and is kept per thread, until the next light set, as
   the `Light2DError` that crosses by position in the order of
   `api/lighting2d.toml`.
2. A set replaces a component the entity already has. On an entity
   without it, the set fails with `ComponentNotFound` and adds nothing,
   immediately or deferred.
3. In a deferred callback a write records an overlay under its own key,
   so a later read in the same callback sees it, and applies at the
   flush.
4. `acacia_shadow_caster_get_shape` writes up to `cap` vertices into `buf`
   and always writes the full vertex count to `total`; a null `buf` queries
   only the count. `acacia_shadow_caster_set_shape` validates through
   `check_set_shadow_caster_shape`, records `Light2DError::ShapeOutOfRange`
   on refusal, and skips unchanged writes (as does `clear`).

## Dependencies

- `acacia-light2d`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/` drives the exports inside `enter_world`: light and caster
  round trips with a cookie of every texture kind, one kind beside
  another, sets without the component, refused values and their last
  error, deferred overlays, null buffers and the probe.
- Steps: `breadth.acacia-light2d-ffi`; `fast.bindgen-consistency`
  checks the bindings generated from `api/lighting2d.toml`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-lighting2d` feature.
