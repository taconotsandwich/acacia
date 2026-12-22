# acacia-net-cdylib

The native library `acacia_net` that managed C# code loads for networking:
a `cdylib` over `acacia-net-ffi` with no code of its own.

Package: `acacia-networking`. Zone: runtime.

## Responsibilities

- Links the `acacia_net_*` C exports of `acacia-net-ffi` into one shared
  library, named `acacia_net` (`[lib] name`), the same name as the
  `acacia-net` rlib.
- Holds no logic and no unsafe code: `src/lib.rs` is
  `#![forbid(unsafe_code)]`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `RETAIN_NET_EXPORTS`, the only item |

## Key types

- `RETAIN_NET_EXPORTS`: a `#[used]` static holding
  `retain_domain_ffi_exports`, the function `domain_ffi_exports!`
  generates in `acacia-net-ffi`.

## Invariants and decisions

1. The library name is the import name the generated C# bindings use
   (`NetLibName` in `dotnet/Acacia/Engine/NativeMethods.g.cs`; native
   builds also route `WorldNetLibName` to it). `is_engine_import_name` in
   `acacia-dylib` reserves it, so a native plugin cannot take it.
2. The static reference to `retain_domain_ffi_exports` keeps every export
   in the `DOMAIN_FFI_EXPORTS` table linked; the crate adds no symbol of
   its own.
3. `acacia-net-ffi` is a dependency with `quic` and `websocket` on, so the
   library holds every networking export whatever features the build names.

## Dependencies

- `acacia-net-ffi` only.
- No workspace crate depends on it. `.config/just/managed-native-ffi`
  builds it with `-p acacia-net-cdylib` and stages the library beside
  `acacia_http_server` and `acacia_runtime` for the managed tests.

## Testing

- `src/tests/lib/mod.rs`: `retains_the_network_abi` calls the retain
  function and checks `acacia_net_authenticated_abi` against
  `AUTHENTICATED_ABI`.
- Steps: `breadth.acacia-net-cdylib`; `fast.managed-native-ffi`,
  `net.managed-native-ffi` and `tween.managed-native-ffi` build and stage
  it.

## Entry points

- The `acacia_net_*` exports of `acacia-net-ffi`, from the shared library.
