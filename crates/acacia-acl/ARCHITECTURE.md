# acacia-acl

Compressed scalar keyframe storage over the ACL animation compression
library: a C++ bridge to the vendored ACL and RTM sources, and the safe
`Keyframes` type that owns the compressed bytes.

Package: none. Zone: runtime.

## Responsibilities

- Owns `Keyframes`: one to four float components per key, at most
  1,048,576 keys, stored as validated ACL bytes.
- Encodes keys at a given precision (`authoring` feature) and reads any
  key back by index. Time mapping and interpolation belong to the caller;
  the codec never resamples authored timestamps.
- Holds no engine types and depends on no workspace crate.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `Keyframes`, `Error`, the `extern "C"` declarations, serde as the raw ACL byte string |
| `src/wasm_shim.rs` | `wasm32-unknown-unknown` allocator backing (`acacia_acl_wasm_alloc`, `acacia_acl_wasm_free`) over `std::alloc` |
| `src/tests/mod.rs` | Proptests and unit tests; the `authoring` tests compile only with that feature |
| `native/layout.h` | `acacia_acl::validate`, the byte layout the bridge accepts before ACL reads it; `max_keys` is 1048576 |
| `native/bridge.cpp` | `acacia_acl_create`, `_destroy`, `_data`, `_size`, `_key`, and with `ACACIA_ACL_AUTHORING`, `acacia_acl_encode` |
| `native/wasm-shim/` | Freestanding C++17 standard header shims used when compiling for `wasm32-unknown-unknown` |
| `native/tests.cpp` | Standalone C++ check of the authoring path and out-of-range key reads |
| `build.rs` | Checks the vendored sources of a checkout, compiles `native/bridge.cpp` with `cc` (freestanding without exceptions/RTTI on `wasm32-unknown-unknown`), defines `ACACIA_ACL_AUTHORING` under `authoring` |

## Key types

- `Keyframes`: a cheap clone over an `Arc` of the native handle. `len`,
  `components`, `key` and `as_bytes` read it; `from_bytes` and `encode`
  make one. It serializes as the bare ACL byte string, and deserializing
  runs `from_bytes`.
- `Error`: refusal of bytes (`InvalidData`), of encode arguments checked
  before native code runs (`InvalidInput`), and of the native encoder
  (`EncodingFailed`). Encode inputs must be finite, with one to four
  components and one to 1048576 keys.

## Flow

`acacia-animation3d` encodes curve key values with `Keyframes::encode`
when it imports or authors a clip (its `authoring` feature), and its
clips deserialize stored bytes, which runs `Keyframes::from_bytes`.
`acacia_acl_create` checks the layout, copies the bytes into owned
64-byte-aligned storage, asks ACL to validate the tracks, then decodes
every key once and refuses a non-finite value. `Keyframes::encode` hands
ACL's output back through the same constructor, so encoded and loaded
data pass the same checks.

## Invariants and decisions

1. A handle exists only after full validation. Arbitrary bytes never reach
   ACL unvalidated.
2. The native storage is immutable after creation and is freed once, when
   the last `Keyframes` clone drops. The manual `Send` and `Sync` impls rely
   on that. Every bridge entry catches C++ exceptions when exceptions are
   enabled; `wasm32-unknown-unknown` builds compile freestanding with
   `-fno-exceptions -fno-rtti` against `native/wasm-shim/` and route
   allocations through `src/wasm_shim.rs`.
3. The bridge accepts only ACL's scalar track layout (version 10) and
   `static_assert`s ACL's header sizes, so a different vendored ACL fails to
   compile instead of misreading data.
4. The crate refuses big-endian targets at compile time.
5. `build.rs` never downloads or changes sources: in a checkout it runs CMake
   on `.config/vendor/sources.cmake` in check-only mode and fails with a
   request to run `just vendor` when the vendored ACL or RTM is missing. The
   source a bundle ships, which `engine-build.json` at its root marks, was
   checked by the bundle's own build, so building a game needs no CMake.

## Dependencies

- No workspace crates. External: `serde`, `thiserror`, and `cc` at build
  time; CMake where a checkout is built.
- Dependents: `acacia-animation3d`, which turns on this crate's
  `authoring` feature from its own `authoring` feature and in its tests.

## Features

- `authoring`: compiles the encoder (`Keyframes::encode`, the C
  `acacia_acl_encode`) and defines `ACACIA_ACL_AUTHORING` for the bridge.

## Testing

- `src/tests/mod.rs`: a proptest that arbitrary bytes never yield an
  unvalidated handle, header checks, and, with `authoring`, round trips,
  bounds, the key limit and cross-thread clones.
- `native/tests.cpp` is a standalone C++ program; no verifier step
  builds it.
- `breadth.acacia-acl` runs the default build, so the `authoring` tests
  do not run in that step.

## Entry points

- `Keyframes::from_bytes` (validated load) and `Keyframes::encode`
  (`authoring` only).
