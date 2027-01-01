# acacia-persistence-ffi

The C ABI C# scripts use for saves and options, over `acacia-storage`.

Package: `acacia-persistence`. Zone: runtime.

## Responsibilities

- Exports save slot write, read, list, delete and exists, their async
  forms, and options load, save and change polling. Holds no storage logic.
- Never creates a store: it reaches the one the runtime installs, and
  without it a call reports `MissingRequiredComponent`.

## Layout

| Module | Responsibility |
|---|---|
| `slots` | The blocking save slot exports |
| `async_ops` | The async save exports: the store's `SaveTask` and then its result, in a `SyncHandleTable`, options writes among them |
| `options` | `acacia_options_load`, `acacia_options_save`, `acacia_options_poll_changes` |
| `test_fixtures` | A pinned world whose store keeps its keys in memory, also set for threads with no world bound, with `test-fixtures` |
| crate root (`src/lib.rs`) | `acacia_persistence_last_error`, `SaveSystem` and `Options` lookup, the store the runtime sets (`set_store`), error mapping, slot names, write arguments and the slot list layout, output buffers, the export table, `register` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `persistence` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Every export reaches one store: on a thread with a world bound, that
   world's `SaveSystem` and `Options`; on any other thread, the store the
   runtime set through `set_store`. So the exports answer on any thread. Async
   work runs on that store's worker, so C# operations keep the order they
   started in and keep their order against Rust's; blocking calls run on
   the calling thread. With no store to reach, a call reports
   `MissingRequiredComponent`, and an async call returns handle 0, with the
   error in the last-error buffer; an operation the store refuses, such as
   one on a slot name it does not accept, returns a handle whose take
   reports the error.
3. Output buffers always get the length and get the bytes only when they
   all fit. `acacia_save_async_take` keeps a result its buffer is too
   small for; a complete copy or an error removes it.
4. `PersistenceError::IO`, `FlushTimedOut` and `WorkerPanicked` map to
   `InternalError`, every other storage error to `InvalidArgument`; an
   empty slot or options type is `ComponentNotFound`. A slot name crosses
   as UTF-8 bytes and a length. A write carries its data version and a
   thumbnail as width, height and RGBA8 pixels, zero width and height and
   no pixels for none; a negative data version or a thumbnail whose pixels
   do not match its size is refused before the store sees it. Slot lists
   cross in `encode_slots`'s little-endian layout, thumbnails included,
   which `SaveSystem` in C# reads. `acacia_persistence_last_error`
   answers the `persistence_error_code` byte of the `PersistenceError` this
   thread's error buffer holds the message of, or 255 when the message is
   not one; C# throws `PersistenceException` from it.
5. `register` installs `reset_administrative_state`, which drops every
   async operation, as an administrative reset hook. The handles stay
   refused, also once new operations start. An operation already
   started still runs on its store's worker. The set store is not reset
   state: the runtime's install sets it and its persistence shutdown hook
   clears it, before its flush; one runtime per process sets it.
6. `acacia_options_load` reads the store's options cache and never the
   backend. `acacia_options_save` updates the cache and returns the handle
   of the write that carries the save, which completes, is taken and is
   disposed through the `acacia_save_async_*` exports like a slot write's.
   A save that does not start, with no `Options` resource or an options
   document the store could not read, returns 0 with the error in the
   last-error buffer. A write that fails also reaches the runtime's log.

## Dependencies

- `acacia-storage`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`.
  Dependent: `acacia-runtime` (`acacia-persistence`).

## Features

- `test-fixtures`: the `acacia_test_persistence_*` exports the managed
  test suite calls. Off in shipped builds; turned on by `test-fixtures`
  of `acacia-runtime`.

## Testing

- `src/tests/mod.rs` drives the exports against a temporary manager;
  `every_persistence_export_is_registered` holds invariant 1.
  `src/tests/runtime_store.rs` holds invariant 2 from threads with no world
  bound.
- `dotnet/Acacia/Engine/Tests/NativePersistenceStore.cs` drives C#
  options and saves through the fixture exports.
- Steps: `breadth.acacia-persistence-ffi`; `fast.bindgen-consistency` for
  the bindings from `crates/acacia-bindgen/api/persistence.toml`;
  `fast.dotnet-engine-tests` for the C# side.

## Entry points

- The C exports, called from `dotnet/Acacia/Engine/Persistence/` and kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`;
  `set_store`, called from `crates/acacia-runtime/src/persistence.rs`.
