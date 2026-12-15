# acacia-editor-ffi

The C ABI boundary for `acacia-editor`: owns the generational handle
tables for live editor hosts and JSON response buffers, validates
incoming request buffers, and exports the host destroy, dispatch and
buffer-free functions that `acacia-editor-cdylib` links into
`libacacia_editor`.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Holds live editor host instances (`EditorHost` + `EditorSession`) in a
  generational `SyncHandleTable` so no raw pointer crosses the C ABI.
- Holds dispatched JSON response byte buffers in a generational
  `SyncHandleTable` until the caller frees them by id.
- Reads incoming request buffers through `acacia_ffi_abi::utf8` and
  guards every C ABI export with `acacia_ffi_abi::guard` / `guard_or`.
- Exposes `create_editor_host` and `retain_exports` for
  `acacia-editor-cdylib`, which registers linked package editors and
  exports `acacia_editor_host_create`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `AcaciaEditorHostHandle`, `AcaciaEditorHostBuffer`, `create_editor_host`, `retain_exports`, and the C ABI exports `acacia_editor_host_destroy`, `acacia_editor_host_dispatch_json` and `acacia_editor_host_free_buffer` |
| `src/tests/mod.rs` | Unit tests for host dispatch, null/invalid request handling, buffer lifecycle, double-destroy and stale generational handle rejection |

## Key types

- `AcaciaEditorHostHandle`: pairs one stateless `EditorHost` with its
  `EditorSession` inside the handle table.
- `AcaciaEditorHostBuffer`: `#[repr(C)]` triple `(id, ptr, len)` naming
  response bytes owned by `RESPONSES` until `acacia_editor_host_free_buffer`.

## Flow

1. `acacia-editor-cdylib::acacia_editor_host_create` calls
   `create_editor_host` with the linked package-editor registration hook,
   inserting an `Arc<Mutex<AcaciaEditorHostHandle>>` into `HOSTS` and
   returning its generational `u64` id (or `0` on failure).
2. `acacia_editor_host_dispatch_json` clones the `Arc` from `HOSTS`
   without holding the table lock during dispatch, reads the UTF-8
   request slice through `acacia_ffi_abi::utf8`, runs
   `handle.host.dispatch_json(&mut handle.session, request_json)`, and
   stores the response bytes in `RESPONSES`.
3. `acacia_editor_host_free_buffer` and `acacia_editor_host_destroy`
   remove the entry by generational id and return `StatusCode::Ok`,
   `StatusCode::InvalidArgument` (for `0`), or `StatusCode::InvalidHandle`
   (for a stale, forged or already-destroyed id).

## Invariants and decisions

1. Neither host handles nor response buffers ever cross the C ABI as
   allocations freed from raw pointers; both live in generational
   `SyncHandleTable` tables so double-destroy and stale ids return error
   statuses instead of undefined behavior.
2. `HOSTS` stores `Arc<Mutex<AcaciaEditorHostHandle>>` so dispatching on
   one host never holds the global table lock across route execution.
3. Every `extern "C"` export runs through `acacia_ffi_abi::guard` or
   `acacia_ffi_abi::guard_or`.

## Dependencies

- `acacia-editor`, `acacia-editor-protocol`, `acacia-ffi-abi`,
  `acacia-scripting-core`.
- Dependent: `acacia-editor-cdylib`.

## Features

- `import-worker-fixtures`: forwards `acacia-editor/import-worker-fixtures`
  so test builds of `acacia-editor-cdylib` can drive the fixture import
  worker.

## Testing

- `src/tests/mod.rs` exercises JSON dispatch, null/invalid requests,
  buffer id lifecycle, double-destroy and stale generational host ids.
- Step: `breadth.acacia-editor-ffi`.

## Entry points

- `create_editor_host`, `retain_exports` (called by
  `acacia-editor-cdylib`).
- `acacia_editor_host_destroy`, `acacia_editor_host_dispatch_json`,
  `acacia_editor_host_free_buffer` (`#[unsafe(no_mangle)]`, exported
  through `acacia_ffi_abi::native_export` on Windows MSVC).
