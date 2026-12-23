# acacia-tween-ffi

The C ABI that C# scripts use for tweening: `extern "C"` exports over the
native playback runtime of `acacia-tween`.

Package: `acacia-tweening`. Zone: runtime.

## Responsibilities

- Exports definitions, starts, control, waits, outputs, field bindings,
  previews, advance, callback dispatch, capacity and reset. Holds no
  tween logic.

## Layout

| Module | Responsibility |
|---|---|
| `definition`, `playback`, `control`, `wait` | Encoded definitions (`engine::clip_deserialize`), `TweenStartFfi` direct starts, snapshots, control, observer leases and the wait bridge |
| `dispatch`, `session`, `preview`, `output`, `binding` | Callback epochs and failure reports, reset begin and end, preview sessions, output storage, registered field metadata |
| `capacity`, `diagnostics`, `error` | Capacity and statistics, snapshot and diagnostic copies, the error boundary and `acacia_tween_last_error` |
| `ffi_types` | Includes `src/ffi_types_tween.rs`, written by `acacia-bindgen` from `api/tween.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`, the `tween` export table; `TweenStartFfi`,
  `TweenSnapshotFfi`, `TweenDispatchReportFfi`, which C# fills or reads.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Each export that can fail runs inside `error::boundary`: a panic
   becomes `StatusCode::InternalError`, and the tween error of the last
   call on the thread stays readable through `acacia_tween_last_error`;
   a nested call keeps the outer call's error. `error::status` maps
   `TweenError::Allocation`, capacities passed to `acacia_tween_init` or
   `acacia_tween_init_capacity` that cannot be allocated, to
   `StatusCode::InvalidArgument`, with `FfiTweenError::ALLOCATION` as the
   last error.
3. Ownership crosses only on success: definitions, callback failure reports,
   output leases, preview leases and playback leases are stored in
   `SyncHandleTable` instances and cross as generational `u64` ids, so a
   stale or repeated release returns `StatusCode::InvalidHandle`. A failed
   play leaves managed callback ids with the caller. A wait callback must
   not unwind, touch the world or run user code.

## Dependencies

- `acacia-tween` (`script-bridge`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-ecs`, `acacia-core`, `acacia-curve`,
  `acacia-value`, `acacia-events`. Dependent: `acacia-runtime`.

## Features

- Target features (`dimension-3d`, `audio`, `ui`, ...) forward to
  `acacia-tween`; `test-fixtures` adds the `acacia_test_tween_*` exports.

## Testing

- `tests/integration/`, one binary with a counting global allocator,
  holds invariant 1 (`domain_table_registers_every_no_mangle_export`)
  and, refusing large allocations, the install failure of invariant 2;
  `src/tests/` covers the error boundary and outputs.
- Steps: `breadth.acacia-tween-ffi`, `isolation.tween-ffi-test-compile`,
  `tween.native-audio`, `tween.allocations`, `tween.managed`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`; `register`, called from
  `crates/acacia-runtime/src/package_ffi.rs`.
