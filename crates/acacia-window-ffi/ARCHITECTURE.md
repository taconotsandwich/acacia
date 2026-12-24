# acacia-window-ffi

The C ABI that C# scripts use for windows: `extern "C"` exports over the
`acacia-window` resources, addressed by window id.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- Exports window creation, listing, getters, setters and close requests.
  Each runs the `acacia_window::engine` read or write that a Rust
  script's `Window` runs; nothing here touches a native window.
- Exports the monitor list a backend reported into `Monitors`, one
  monitor and one video mode at a time by index.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the `domain_ffi_exports!` table, `write_window_command` and `with_window_state_by_id` over the engine's `write_window` and `read_window_state`, `window_error_status`, `ensure_window_resources`, `u8` encodings |
| `lifecycle` | `acacia_window_create`, `acacia_window_exists`, `acacia_window_primary_id`, `acacia_window_count`, `acacia_window_get_ids` |
| `properties` | Per-window getters and setters: size, minimum size, position, maximize, dropped files, title, mode, scale, focus, present mode, theme, cursor, attention, close |
| `monitors` | `acacia_window_monitors_get_generation`, `_count`, `_get`, `_get_name` and `_get_video_mode` over `Monitors`; a window's monitor and video mode: `acacia_window_get_monitor_by_id`, `_set_monitor_by_id`, `_get_video_mode_by_id`, `_set_video_mode_by_id` |
| `ffi_types` | Includes `src/ffi_types_window.rs` (`FfiWindowMode`, `FfiWindowDescriptor`, `FfiMonitorInfo`), written by `acacia-bindgen` from `window.toml` and `window_monitors.toml` in `crates/acacia-bindgen/api/` |

## Key types

- `FfiWindowDescriptor`: what `acacia_window_create` takes;
  `FfiMonitorInfo`: what `acacia_window_monitors_get` writes;
  `DOMAIN_FFI_EXPORTS`: the `acacia-window-ffi` export table.

## Invariants and decisions

1. An unknown window id returns `InvalidHandle`; a pointer operation the
   platform's `PointerCapabilities` refuses returns `Unsupported`, and
   neither changes state or queues a command.
2. A cursor grab is never refused here and leaves the state as is: the
   backend falls back and records the mode it applied.
3. `acacia_window_create` checks the descriptor with the engine's
   `check_create_window` before `Windows::create` allocates an id; a
   refused window publishes no id and queues no command.
4. A primary window change updates `Windows` and `WindowState` alike.
5. Flag and enum getters return 255 on error; the title getter returns
   its byte length, negated when the buffer is null or too small. The
   minimum size and position getters write through out pointers and
   return 1, or 0 when the window has none, or 255 on error.
6. A write first gives the world the window resources it lacks, with
   `ensure_window_resources`, so C# can write before a backend runs.
7. A title or size is judged with the engine's `*_values` checks before
   the world is read, so a bad one returns `InvalidArgument` even with no
   world bound.
8. A world no backend has reported to lists no monitors at generation 0.
   A monitor or video mode the list does not have returns
   `InvalidArgument`; what the platform cannot do, moving a windowed
   window where monitors have no position or exclusive fullscreen where
   they list no video modes, returns `Unsupported`. Before the first
   report neither is refused: the request is queued for the backend.
9. Sizes and refresh rates cross as `i32`, as a window's size does. A
   monitor without a refresh rate writes 0, and a window on a monitor the
   platform does not name writes an empty name, since no monitor has one.

## Dependencies

- `acacia-window`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-ecs`, `acacia-app`, `acacia-core`. Dependents:
  `acacia-runtime`, and `acacia-input-ffi` with its `window` feature.

## Testing

- `src/tests/window/`, calling the exports against a test world. Steps:
  `breadth.acacia-window-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, called from `Window.cs`, `Window.Monitor.cs` and
  `Monitors.cs` in `dotnet/Acacia/Engine/Window/` and kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`;
  `register`, called from `crates/acacia-runtime/src/package_ffi.rs`.
