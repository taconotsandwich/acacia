# acacia-water-ffi

The C ABI that C# scripts use for water: `WaterSurface` and `Buoyancy`
reads and writes, and batched height sampling.

Package: `acacia-water`. Zone: runtime.

## Responsibilities

- Reads and writes `WaterSurface` and `Buoyancy` whole, as one plain
  struct each, through `acacia_scripting_core::checked_write`.
- Samples the water at a batch of world positions with `Water::try_sample`
  on the world's `Water` resource.
- Holds no logic: each export converts and calls `acacia-water`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `FfiWaterSurface`, `FfiBuoyancy`, `FfiWaterSample`, the five exports, the export table and `register` |
| `component_probe` | `exists`: component kinds `78` (water surface) and `79` (buoyancy) |

## Key types

- `FfiWaterSurface`: `WaterSurface` field for field; `kind` crosses as
  `engine::water_kind_index`, `0` ocean and `1` lake.
- `FfiWaterSample`: height, normal and error bound of one sample.
- `DOMAIN_FFI_EXPORTS`: the `water` table, five exports.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the table and in
   `api/water.toml`, read by `acacia-bindgen` through `API_SOURCE_DIRS`.
2. A write is converted and validated the way a scene load does before
   it touches the world, so an unknown kind or a rejected value leaves
   the component unchanged.
3. Sampling reads the `Water` the last fixed step left, so an
   edit to a surface moves the water from the next fixed step on.
4. `acacia_water_sample` writes `1` to `out_found` and the sample where
   water covers a position, and `0` elsewhere, leaving that sample
   untouched. An empty batch succeeds without a world.

## Dependencies

- `acacia-water` (`runtime`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `glam`. Dependent:
  `acacia-runtime`.

## Testing

- `src/tests/`: the component probe finds both components.
- `tests/integration/main.rs` and `tests/integration/buoyancy.rs`: round
  trips, rejected and deferred writes; sampling with and without water,
  missing buffers and an empty batch.
- Steps: `breadth.acacia-water-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked through `bindings/output/ffi_retain.rs`.
- `register` installs the component probe and retains the export table;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
