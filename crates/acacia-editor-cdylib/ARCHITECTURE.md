# acacia-editor-cdylib

The C ABI library of `acacia-editor`: a `cdylib` named `acacia_editor`
that the managed editor host (`dotnet/Acacia/Editor/NativeEditorHost.cs`)
loads as `libacacia_editor`.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Re-exports `acacia-editor` (`pub use acacia_editor::*`), which carries
  the `acacia_editor_host_destroy`, `acacia_editor_host_dispatch_json`
  and `acacia_editor_host_free_buffer` exports.
- Defines `acacia_editor_host_create`, which fills the editor route
  registry with the package editors linked into this library. Holds no
  other logic.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The re-export and `acacia_editor_host_create` |

## Key types

- `host::AcaciaEditorHostHandle` (from `acacia-editor`): the opaque handle
  the export returns; `host::create_editor_host` builds it.

## Invariants and decisions

1. `acacia-editor` defines its own `acacia_editor_host_create` only under
   `cfg(test)`, so the library build has exactly one definition: this
   crate's.
2. A package editor's routes reach the managed host only if its
   `editor-package-*` feature links it here and its `register` runs in
   `acacia_editor_host_create`.

## Dependencies

- `acacia-editor`, `acacia-editor-protocol`; optional
  `acacia-terrain-editor` and `acacia-tilemap-editor` (with `host`);
  `acacia-ffi-abi` on Windows MSVC.
- No Rust dependents; `dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj`
  builds it before the managed editor tests.

## Features

- `editor-package-acacia-terrain2d`, `editor-package-acacia-tilemap3d`:
  link the terrain and tilemap package editors and register their
  routes. The managed test project turns both on.

## Testing

- `src/tests/lib/mod.rs` holds one empty test: building it proves the
  facade compiles and links.
- Step: `breadth.acacia-editor-cdylib`.

## Entry points

- `acacia_editor_host_create` (`#[unsafe(no_mangle)]`, exported through
  `acacia_ffi_abi::native_export` on Windows MSVC).
