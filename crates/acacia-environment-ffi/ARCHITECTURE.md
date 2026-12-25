# acacia-environment-ffi

The C ABI that C# scripts use for the environment: the four component
structs and queries on the CPU atmosphere model.

Package: `acacia-environment3d`. Zone: runtime.

## Responsibilities

- Reads and writes `Atmosphere`, `SkyCubemap`, `VolumetricClouds` and
  `VolumetricFog` whole through `acacia_scripting_core::scripted_component`.
- Exposes `AtmosphereMedium` and `MediumSample` as `FfiAtmosphereMedium`
  and `FfiMediumSample` with their queries, which need no world.
- Holds no logic: each export converts and calls `acacia-environment`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `FfiAtmosphere`, `FfiSkyCubemap`, their get and set exports, the export table and `register` |
| `clouds` | `FfiVolumetricClouds`, `acacia_environment_clouds_get`, `acacia_environment_clouds_set` |
| `fog` | `FfiVolumetricFog`, `acacia_environment_fog_get`, `acacia_environment_fog_set` |
| `medium` | The fifteen medium queries, from `acacia_environment_medium_earth` to `acacia_environment_medium_transmittance_to_top` |
| `component_probe` | `exists`: component kinds `73` (atmosphere), `74` (sky cubemap), `75` (clouds), `83` (fog) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `environment` table, 23 exports.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the table and in
   `api/environment.toml` or `api/medium.toml`, via `API_SOURCE_DIRS`.
2. A write is validated as a scene load does before it touches the world,
   so a rejected value changes nothing; a deferred write is recorded in
   the script overlay, so the script reads back what it queued.
3. A texture asset crosses as its 16 id bytes, all zero when unset; the
   cloud shadow flag is exactly `0` or `1`.
4. Medium queries return `InvalidArgument` for null pointers or radii
   without finite, positive ray geometry, leaving the output untouched.

## Dependencies

- `acacia-environment` (`runtime`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-core`, `glam`, `uuid`. Dependent: `acacia-runtime`.

## Testing

- `src/tests/`: the component probe finds all four components.
- `tests/integration/`: round trips, rejected and deferred writes, medium
  queries against the Rust model, and
  `domain_table_registers_every_no_mangle_export`.
- Steps: `breadth.acacia-environment-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked through `bindings/output/ffi_retain.rs`.
- `register` installs the component probe and retains the export table;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
