# acacia-cloth-ffi

The C ABI that C# scripts use for cloth: tuning the solver of a `Cloth`
and keeping the list of capsules and spheres it is skinned against.

Package: `acacia-cloth`. Zone: runtime.

## Responsibilities

- Sets the solver parameters of `Cloth`; the skinning coefficients are
  authored on the component and have no export.
- Adds colliders that reference the entity carrying them, removes them
  by that entity, and clears them.
- Holds no cloth logic: each export validates and writes the component.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The export table and `register` |
| `config` | Solver parameters |
| `colliders` | Add, remove and clear capsule and sphere colliders |
| `component_probe` | `exists`: component kind `11` (cloth) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `cloth` table, fourteen exports.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the table and in
   `api/cloth.toml`, read by `acacia-bindgen` through `API_SOURCE_DIRS`.
2. Arguments are checked before the world is touched, so a rejected call
   leaves `Cloth` unchanged; valid writes route through
   `acacia_scripting_core::checked_write` and `acacia_cloth::engine`, so
   deferred dispatch records an overlay clone and queues the live write
   while immediate calls land at once.
3. An add refuses a collider entity that is not alive, since it would
   never collide; a remove accepts one, so a script can tidy up.

## Dependencies

- `acacia-cloth` (`runtime`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `glam`. Dependent:
  `acacia-runtime`.

## Testing

- `tests/integration/main.rs`: rejection before world access, collider
  removal, dead colliders, a gravity write landing on the component, and
  `domain_table_registers_every_no_mangle_export`.
- Steps: `breadth.acacia-cloth-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs` and wrapped by
  `dotnet/Acacia/Engine/Cloth/Cloth.cs`.
- `register` installs the component probe;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
