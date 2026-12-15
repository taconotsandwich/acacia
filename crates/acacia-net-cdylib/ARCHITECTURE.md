# acacia-net-cdylib

The native library `acacia_net` that managed C# code loads for networking:
a `cdylib` over `acacia-net` with no code of its own.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Links the `acacia_net_*` C exports of `acacia-net` (its `ffi` module)
  into one shared library, named `acacia_net` (`[lib] name`), the same
  name as the `acacia-net` rlib.
- Holds no logic and no unsafe code: `src/lib.rs` is
  `#![forbid(unsafe_code)]` plus a `#[used]` reference to
  `acacia_net::retain_cdylib_exports`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `RETAIN_NET_EXPORTS` referencing `acacia_net::retain_cdylib_exports` |

## Key types

None.

## Invariants and decisions

1. The C exports exist only when `acacia-net` is built with
   `script-bridge`, which gates its `ffi` module. The crate has no such
   feature itself: callers add `--features acacia-net/script-bridge`.
2. The library name is the import name the generated C# bindings use
   (`NetLibName` in `dotnet/Acacia/Engine/NativeMethods.g.cs`; native
   builds also route `WorldNetLibName` to it). `is_engine_import_name` in
   `acacia-dylib` reserves it, so a native plugin cannot take it.
3. `acacia-net` is a dependency with `default-features = false`; the
   crate's `default` feature turns `acacia-net/default` back on, so the
   transports and game-layer modules come from `acacia-net`'s defaults.

## Dependencies

- `acacia-net` only.
- No workspace crate depends on it. `.config/just/managed-native-ffi` and
  `dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj` build it with
  `-p acacia-net-cdylib --features acacia-net/script-bridge`.

## Testing

- `src/tests/lib/mod.rs`: `facade_reexports_the_parent_surface` has an
  empty body; building it checks that the re-export resolves and links.
- Steps: `breadth.acacia-net-cdylib`; `fast.managed-native-ffi`,
  `net.managed-native-ffi` and `tween.managed-native-ffi` build and stage
  it.

## Entry points

- The `acacia_net_*` exports of `acacia-net`'s `ffi` module, from the
  shared library.
