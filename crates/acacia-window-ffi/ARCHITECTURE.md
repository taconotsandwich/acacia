# acacia-window-ffi

The C ABI that C# scripts use for windows: `extern "C"` exports over the
`acacia-window` resources, addressed by window id.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- Exports window creation, listing, getters, setters and close requests.
  Setters queue a `WindowCommand`; nothing here touches a native window.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the `domain_ffi_exports!` table, `update_state_and_queue_by_id`, `with_window_state_by_id`, `ensure_window_resources`, `u8` encodings |
| `lifecycle` | `acacia_window_create`, `acacia_window_exists`, `acacia_window_primary_id`, `acacia_windows_count`, `acacia_windows_get_ids` |
| `properties` | Per-window getters and setters: size, title, mode, scale, focus, vsync, cursor, text input, close |
| `ffi_types` | Includes `src/ffi_types_window.rs` (`FfiWindowMode`, `FfiWindowDescriptor`), written by `acacia-bindgen` from `crates/acacia-bindgen/api/window.toml` |

## Key types

- `FfiWindowDescriptor`: what `acacia_window_create` takes;
  `DOMAIN_FFI_EXPORTS`: the `acacia-window-ffi` export table.

## Invariants and decisions

1. An unknown window id returns `InvalidHandle`; a pointer operation the
   platform's `PointerCapabilities` refuses returns `Unsupported`, and
   neither changes state or queues a command.
2. A cursor grab is never refused here and leaves the state as is: the
   backend falls back and records the mode it applied.
3. `acacia_window_create` validates the descriptor and pointer
   capabilities before `Windows::create` allocates an id; a refused
   window publishes no id and queues no command.
4. A primary window change updates `Windows` and `WindowState` alike.
5. Flag and enum getters return 255 on error; the title getter returns
   its byte length, negated when the buffer is null or too small.

## Dependencies

- `acacia-window`, `acacia-scripting-core`, `acacia-ecs`, `acacia-app`,
  `acacia-core`; `acacia-ffi-abi` on Windows MSVC. Dependents:
  `acacia-script-cs`, and `acacia-input-ffi` with its `window` feature.

## Features

- `test-support`: `test_support` re-exports for `acacia-script-cs`.

## Testing

- `src/tests/window/`, calling the exports against a test world. Steps:
  `breadth.acacia-window-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, called from `dotnet/Acacia/Engine/Window.cs` and kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`;
  `register`, called from `crates/acacia-script-cs/src/package_ffi.rs`.
