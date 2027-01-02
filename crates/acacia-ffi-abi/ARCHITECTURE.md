# acacia-ffi-abi

The checked argument layer of the engine's `extern "C"` exports: it turns
the raw pointers and lengths a managed host passes into references, slices
and strings in one place, and owns the generational id table for objects
the host holds.

Package: none. Zone: runtime.

## Responsibilities

- Owns the parameter types `In`, `Out`, `IdIn` and `IdOut`, which have
  the ABI of `*const T` and `*mut T`, and `required`.
- Owns the checked readers `slice`, `slice_mut`, `out_slice`,
  `query_out_slice`, `utf8` and `c_str`, and the `Len` length types they
  accept.
- Owns the writers `copy_truncating`, `copy_exact`, `write_iter` and
  `out_value`, which fill caller buffers without `unsafe`.
- Owns the shared panic guard (`guard`, `guard_or`, `ExportReturn`) that
  runs every `extern "C"` export and records caught panics in `last_error`.
- Owns `HandleTable<T>`, the mutex-guarded `SyncHandleTable<T>` (with
  `HandleError`), and the thread-local `last_error` buffer under `std`.
- Re-exports `native_export` of `acacia-derive` on Windows MSVC.
- Holds no engine types; without `std` it is `no_std` with `alloc`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `In`, `IdIn`, `IdOut`, `required`, the layout asserts, the re-exports |
| `error` | `ArgError` and its `reason` |
| `guard` | `ExportReturn`, `guard` and `guard_or` |
| `len` | `Len`, sealed, for `i32`, `i64`, `isize`, `u32`, `u64` and `usize` |
| `out` | `Out` (`write`, `reborrow`) and `out_value` |
| `read` | The pointer-and-length readers |
| `write` | `Copied`, `copy_truncating`, `copy_exact`, `write_iter` |
| `handle` | `HandleTable`, `SyncHandleTable` and `HandleError` |
| `last_error` | Thread-local last-error buffer and the kind and code of a typed refusal (`std`) |

## Key types

- `In<'a, T>`: an `Option<&T>`, null as `None`. `Out<'a, T>`: a
  transparent wrapper over an optional `MaybeUninit` reference that can
  only report null or take one whole value.
- `ArgError`: `Null`, `NegativeLength`, `TooLarge`, `Misaligned` or
  `InvalidUtf8`, each with the offending value.
- `Copied`: how many elements a writer wrote and how many the source
  needs; `copy_truncating` copies what fits and reports the full length.
- `HandleTable<T>`: ids pack a slot index in the low 32 bits and a
  generation in the high 32 bits. `SyncHandleTable<T>` wraps it in a mutex
  for static FFI registries and reports lookup failures through `last_error`
  and `HandleError`.

## Invariants and decisions

1. Compile-time asserts check that `In`, `Out`, `IdIn` and `IdOut` have
   the size and alignment of the raw pointers they replace.
2. The readers refuse null with a nonzero length, a negative or oversized
   length, a misaligned pointer and invalid UTF-8; `query_out_slice`
   treats a null output pointer as a size query.
3. `HandleTable` generations start at 1, so 0 is never a live id;
   removal bumps the generation, so a stale, repeated or forged id finds
   nothing, and a slot whose generation reaches the maximum is retired
   instead of reused. A new slot reserves its place in the free list, so
   removal never allocates.
4. Every `unsafe` block carries a safety comment
   (`clippy::undocumented_unsafe_blocks` warns), and missing docs warn.

## Dependencies

- Workspace: `acacia-derive`, only on Windows MSVC.
- Dependents: the domain `-ffi` crates, `acacia-audio-dsp`, `acacia-scripting-core`,
  `acacia-script-cs`, `acacia-runtime`, `acacia-boot`,
  `acacia-boot-linkcheck`, `acacia-dylib`, `acacia-net` (tests),
  `acacia-tween`, `acacia-ui-mount`, `acacia-ui` (tests)
  and the editor crates.

## Features

- `std` (default): enables `SyncHandleTable`, `HandleError` and `last_error`.

## Testing

- `src/tests/`: one file per module (errors, guard, handles, lengths, `Out`,
  readers, writers), and a `native_export` test that runs on Windows MSVC
  outside Miri.
- `breadth.acacia-ffi-abi`.
- `isolation.engine-no-std-aarch64-check` builds it for a bare-metal
  target with the boot chain.

## Entry points

- The parameter types, readers and writers, used by every `extern "C"`
  export of the `-ffi` crates.
- The shared panic guard (`guard`, `guard_or`, `ExportReturn`), used by
  every `extern "C"` export.
- `HandleTable` and `SyncHandleTable` for host-held objects.
