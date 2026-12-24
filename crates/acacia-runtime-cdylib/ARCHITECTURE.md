# acacia-runtime-cdylib

The workspace's library build of the player: a wrapper package that
links `acacia-runtime` as the `acacia_runtime` `cdylib` and `staticlib`.

Package: none. Zone: runtime.

## Responsibilities

- Names the library `acacia_runtime` and declares its crate types, so a
  wasm32 build produces `acacia_runtime.wasm` and a host build the
  library the managed tests load.
- Adds the Android C++ support link group to the final link, and on
  Linux the run path that finds an install's shared libraries from its
  managed directory, where an install ships the library's test build.
- Holds no logic and no `unsafe` code (`forbid(unsafe_code)`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `RETAIN_RUNTIME_EXPORTS` referencing `acacia_runtime::retain_cdylib_exports` |
| `build.rs` | Android link arguments and the Linux run path |

## Key types

None.

## Invariants and decisions

1. `acacia-runtime` declares a plain `lib` and the `acacia-runtime`
   binary; the `cdylib` and `staticlib` crate types exist only here.
2. Cargo does not pass a dependency build script's link arguments to the
   final `cdylib` link, so `build.rs` repeats the `-lc++_static`,
   `-lc++abi`, `-lunwind` group inside `--start-group`/`--end-group` that
   `acacia-runtime`'s `build.rs` emits for Android.
3. Game builds do not link this package. `acacia-build` generates its
   own host package with the same `acacia_runtime` library name
   (`cargo_target` in `crates/acacia-build/src/build/embedded_host/entry.rs`).

## Dependencies

- `acacia-runtime` with default features off; `default` turns on
  `acacia-runtime/default`, and builds pick other runtime features as
  `acacia-runtime/<feature>`. No workspace crate depends on it.

## Testing

- `src/tests/lib/mod.rs` holds `facade_reexports_the_parent_surface`, an
  empty test whose build proves the wrapper compiles and links.
- Steps: `breadth.acacia-runtime-cdylib`; the wasm32 `web-release`
  builds `isolation.runtime-wasm-web-build` and
  `isolation.runtime-wasm-scaffold-build`, whose `-tripwire` steps check
  that `acacia_runtime.wasm` exports `acacia_runtime_run_web`.
- `.config/just/managed-native-ffi` stages it for managed test steps.
- `acacia-dev-bundle` builds it with `acacia-runtime/test-fixtures` and the
  bundle's runtime features, and ships it as `Bundle::test_runtime_library`.

## Entry points

- The C exports of `acacia-runtime`, among them `acacia_runtime_entry`,
  `acacia_runtime_run_native`, `android_main`, `acacia_runtime_run_web`.
