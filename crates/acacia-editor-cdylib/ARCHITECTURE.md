# acacia-editor-cdylib

The C ABI library of `acacia-editor-ffi`: a `cdylib` named `acacia_editor`
that the managed editor host (`dotnet/Acacia/Editor/NativeEditorHost.cs`)
loads as `libacacia_editor`.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Retains the C ABI exports defined in `acacia-editor-ffi`
  (`acacia_editor_host_destroy`, `acacia_editor_host_dispatch_json`, and
  `acacia_editor_host_free_buffer`) via `acacia_editor_ffi::retain_exports`.
- Defines `acacia_editor_host_create`, which fills the editor route
  registry with the package editors linked into this library and returns a
  generational host handle id from `acacia_editor_ffi::create_editor_host`.
  Holds no other logic.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Export retention and `acacia_editor_host_create` |

## Key types

- Generational `u64` host handle ids backed by `acacia-editor-ffi`'s
  `SyncHandleTable`.

## Invariants and decisions

1. `acacia_editor_host_create` is defined only in this crate so the cdylib
   build has one definition populated with its linked package editors.
2. A package editor's routes reach the managed host only if its
   `editor-package-*` feature links it here and its `register` runs in
   `acacia_editor_host_create`.
3. `acacia_editor_host_create` runs under `acacia_ffi_abi::guard`,
   returning `0` on panic.

## Dependencies

- `acacia-editor-ffi`, `acacia-editor-protocol`, `acacia-ffi-abi`; optional
  `acacia-terrain2d-editor`, `acacia-terrain3d-editor`,
  `acacia-tilemap-editor`, `acacia-tilemap2d-editor` and
  `acacia-tilemap3d-editor` (with `host`).
- No Rust dependents; `.config/just/managed-editor-ffi` stages it into
  `target/acacia-dev/managed-editor-ffi` for
  `dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj`.

## Features

- `editor-package-acacia-terrain2d`, `editor-package-acacia-terrain3d`,
  `editor-package-acacia-tilemap`, `editor-package-acacia-tilemap3d`: link
  the terrain and tilemap package editors and register their routes.
  `.config/just/managed-editor-ffi` turns all four on.
- `import-worker-fixtures`: forwards
  `acacia-editor-ffi/import-worker-fixtures` so the managed editor test
  project can run against the fixture import worker.

## Testing

- `src/tests/lib/mod.rs` tests `acacia_editor_host_create` and
  `acacia_editor_host_destroy` round-trip and double-destroy rejection.
- Steps: `breadth.acacia-editor-cdylib`; `fast.managed-editor-ffi` builds
  and stages the library for `fast.dotnet-editor-tests`.

## Entry points

- `acacia_editor_host_create` (`#[unsafe(no_mangle)]`, exported through
  `acacia_ffi_abi::native_export` on Windows MSVC).
