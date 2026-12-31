# acacia-cloth-ffi

The C ABI that C# scripts use for cloth: reading and tuning the solver of a
`Cloth`.

Package: `acacia-cloth`. Zone: runtime.

## Responsibilities

- Reads and sets the solver parameters of `Cloth`; the skinning coefficients and
  the `Collider3D` entities a cloth collides with are authored on the
  component and have no export.
- Holds no cloth logic: each export reads the component, or validates and
  writes it.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The export table and `register` |
| `config` | Setters of the solver parameters |
| `get` | Getters of the solver parameters |
| `common` | The component read, the checked component write and the argument-rejection status |
| `component_probe` | `exists`: component kind `11` (cloth) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `cloth` table, twenty exports: a getter and a
  setter for each of the ten solver parameters.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the table and in
   `api/cloth.toml`, read by `acacia-bindgen` through `API_SOURCE_DIRS`.
2. Arguments are checked before the world is touched, so a rejected call
   leaves `Cloth` unchanged; valid writes route through
   `acacia_scripting_core::checked_write` and `acacia_cloth::engine`, so
   deferred dispatch records an overlay clone and queues the live write
   while immediate calls land at once.
3. A getter reads through `acacia_scripting_core::checked_write::read_component_with`
   under the overlay key the setters record, so a script reads back its own
   deferred write in the same dispatch and the authored value otherwise. The
   C# wrapper keeps no copy of a parameter.

## Dependencies

- `acacia-cloth` (`runtime`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `glam`. Dependent:
  `acacia-runtime`.

## Testing

- `tests/integration/main.rs`: rejection before world access, a gravity
  write landing on the component, every getter reading an authored
  component, a getter refusing a null output and a missing cloth, and
  `domain_table_registers_every_no_mangle_export`.
- Steps: `breadth.acacia-cloth-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs` and wrapped by
  `dotnet/Acacia/Engine/Cloth/Cloth.cs`.
- `register` installs the component probe and retains the export table;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
