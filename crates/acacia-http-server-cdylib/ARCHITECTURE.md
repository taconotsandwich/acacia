# acacia-http-server-cdylib

The native library `acacia_http_server` that managed C# code loads for the
HTTP server: a `cdylib` over `acacia-http-server-ffi` with no code of its
own.

Package: `acacia-http-server`. Zone: runtime.

## Responsibilities

- Links the `acacia_http_server_*` C exports of `acacia-http-server-ffi`
  into one shared library, named `acacia_http_server` (`[lib] name`).
- Holds no logic and no unsafe code: `src/lib.rs` is
  `#![forbid(unsafe_code)]`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `RETAIN_HTTP_EXPORTS`, the only item |

## Key types

- `RETAIN_HTTP_EXPORTS`: a `#[used]` static holding
  `retain_domain_ffi_exports`, the function `domain_ffi_exports!`
  generates in `acacia-http-server-ffi`.

## Invariants and decisions

1. The library name is the import name the generated C# bindings use
   (`HttpServerLibName` in `dotnet/Acacia/Engine/NativeMethods.g.cs`).
   `is_engine_import_name` in `acacia-dylib` reserves it, so a native
   plugin cannot take it.
2. The static reference to `retain_domain_ffi_exports` keeps every export
   in the `DOMAIN_FFI_EXPORTS` table linked; the crate adds no symbol of
   its own.

## Dependencies

- `acacia-http-server-ffi` only.
- No workspace crate depends on it. `.config/just/managed-native-ffi`
  builds it with `-p acacia-http-server-cdylib` and stages the library
  beside `acacia_net` and `acacia_runtime` for the managed tests.

## Testing

- `src/tests/lib/mod.rs`: `retains_the_http_abi` calls the retain
  function and checks `acacia_http_server_abi_v1` against
  `ACACIA_HTTP_SERVER_ABI_V1`.
- Steps: `breadth.acacia-http-server-cdylib`; `fast.managed-native-ffi`,
  `net.managed-native-ffi` and `tween.managed-native-ffi` build and stage
  it.

## Entry points

- The `acacia_http_server_*` exports of `acacia-http-server-ffi`, from the
  shared library.
