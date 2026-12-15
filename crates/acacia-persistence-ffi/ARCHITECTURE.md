# acacia-persistence-ffi

The C ABI C# scripts use for saves and options, over `acacia-storage`.

Package: `acacia-persistence`. Zone: runtime.

## Responsibilities

- Exports save slot write, read, list, delete and exists, their async
  forms, and options load, save and change polling. Holds no storage logic.
- Never creates a store: without the `SaveSystem` or `Options` resource the
  runtime installs, a call reports `MissingRequiredComponent`.

## Layout

| Module | Responsibility |
|---|---|
| `slots` | The blocking save slot exports |
| `async_ops` | The async save exports: work on `rayon`, results in an `AsyncOpTable` keyed by handle |
| `options` | `acacia_options_load`, `acacia_options_save`, `acacia_options_poll_changes` |
| crate root (`src/lib.rs`) | `SaveSystem` and `Options` lookup, async cache, error mapping, output buffers, the export table, `register` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `persistence` export table.
- `PersistenceResetError`: typed error returned by `reset_administrative_state`.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. An async call clones the world's `SaveSystem` and caches the clone, so a
   call outside world dispatch reaches the last store seen. A failed
   start returns handle 0, with the error in the last-error buffer.
3. Output buffers always get the length and get the bytes only when they
   all fit. `acacia_save_async_take` keeps a result its buffer is too
   small for; a complete copy or an error removes it.
4. `PersistenceError::Io` maps to `InternalError`, every other storage
   error to `InvalidArgument`; an empty slot or options type is
   `ComponentNotFound`. Slot lists cross as JSON `SaveSlotInfo` records.
5. `register` installs `reset_administrative_state`, which drops every
   async operation and the cached `SaveSystem`, as an administrative reset hook.

## Dependencies

- `acacia-storage`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-core`, `rayon`, `serde_json`; `acacia-ffi-abi` on
  Windows MSVC. Dependent: `acacia-script-cs` (`acacia-persistence`).

## Testing

- `src/tests/mod.rs` drives the exports against a temporary manager;
  `every_persistence_export_is_registered` holds invariant 1.
- Steps: `breadth.acacia-persistence-ffi`; `fast.bindgen-consistency` for
  the bindings from `crates/acacia-bindgen/api/persistence.toml`.

## Entry points

- The C exports, called from `dotnet/Acacia/Engine/Persistence/` and kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-script-cs/src/package_ffi.rs`.
