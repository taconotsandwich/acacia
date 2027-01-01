# acacia-window-ffi

The C ABI that C# scripts use for windows: `extern "C"` exports over the
`acacia-window` resources, addressed by window id.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- Exports window creation, listing, getters, setters and close requests.
  Each runs the `acacia_window::engine` read or write that a Rust
  script's `Window` runs; nothing here touches a native window.
- Exports clipboard reads and writes as operations behind handles: each
  keeps the `acacia_core::Task` the engine returns until C# takes its
  result.
- Exports the monitor list a backend reported into `Monitors`, one
  monitor and one video mode at a time by index.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, the `domain_ffi_exports!` table, `write_window_command` and `with_window_state_by_id` over the engine's `write_window` and `read_window_state`, `window_error_status` and `acacia_window_last_error`, `ensure_window_resources`, `u8` encodings |
| `lifecycle` | `acacia_window_create`, `acacia_window_exists`, `acacia_window_primary_id`, `acacia_window_count`, `acacia_window_get_ids` |
| `properties` | Per-window getters and setters: size, minimum size, position, maximize, dropped files, title, mode, scale, focus, present mode, theme, cursor, keep screen awake, icon, attention, close |
| `clipboard` | `acacia_window_read_clipboard_text_async_by_id` and `acacia_window_write_clipboard_text_async_by_id`, plus `_is_complete`, `_take` and `_dispose` |
| `file_dialog` | `acacia_window_open_file_dialog_async_by_id` and `acacia_window_save_file_dialog_async_by_id` (length-prefixed UTF-8 options and results), plus `_is_complete`, `_take` and world-independent `_dispose` |
| `monitors` | `acacia_window_monitors_*` and `acacia_window_{get,set}_{monitor,video_mode}_by_id` |
| `screen` | `acacia_window_get_{safe_area,display_cutouts,orientation,allowed_orientations}_by_id` and `acacia_window_set_allowed_orientations_by_id`: a status with the value in an output; the cutout read writes the count and copies only when every cutout fits |
| `test_fixtures` | With `test-fixtures`: stand-in backend helpers for clipboard, file dialogs, keep-screen-awake, reported-screen, allowed-orientation and icon-resolver tests |
| `ffi_types` | Includes `src/ffi_types_window.rs` (`FfiWindowMode`, `FfiWindowDescriptor`, `FfiWindowSafeArea`, `FfiWindowDisplayCutout`, `FfiMonitorInfo`), written by `acacia-bindgen` from `window.toml` and `window_monitors.toml` in `crates/acacia-bindgen/api/` |

## Key types

- `FfiWindowDescriptor`: what `acacia_window_create` takes;
  `FfiMonitorInfo`: what `acacia_window_monitors_get` writes;
  `DOMAIN_FFI_EXPORTS`: the `acacia-window-ffi` export table.

## Invariants and decisions

1. An unknown window id returns `InvalidHandle`; a pointer operation the
   platform's `PointerCapabilities` refuses returns `Unsupported`, and
   neither changes state or queues a command.
   A `WindowError` also leaves its number for `acacia_window_last_error`,
   which C# reads, and so clears, to throw a `WindowException`; 255 is none.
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
8. A clipboard exchange begins only in a world a window backend serves:
   unlike a write, it gives the world no resources, because a request in
   a world without `WindowInputFrames` would never be answered. One that
   cannot begin returns handle 0 with the last error set.
9. Clipboard handles live in a `SyncHandleTable`. An id carries its
   slot's generation and is unique in that table only, so a stale or
   twice released handle returns `InvalidHandle`, even after a new
   exchange has taken its slot. A take releases the handle once the text
   fits the buffer or the exchange failed; C# disposes a handle it stops
   waiting on. A failed exchange returns `NotReady`, or `InvalidHandle`
   for a closed window; a take of a pending one returns `InvalidArgument`
   and keeps it.
10. A world no backend has reported to lists no monitors at generation 0.
    A monitor or video mode the list does not have returns
    `InvalidArgument`; what the platform cannot do, moving a windowed
    window where monitors have no position or exclusive fullscreen where
    they list no video modes, returns `Unsupported`. Before the first
    report neither is refused: the request is queued for the backend.
11. File dialog options and selected paths cross as length-prefixed UTF-8
    (never NUL-terminated). File dialog handles live in a process-wide
    `SyncHandleTable`, so `acacia_window_file_dialog_async_dispose` runs
    safely from CLR finalizer threads without a bound world. If handle
    insertion fails because the table is full, the active dialog request on
    `WindowFileDialogs` is cancelled so no dialog is orphaned or left busy.

## Dependencies

- `acacia-window`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-ecs`, `acacia-app`, `acacia-core`. Dependents:
  `acacia-runtime`, and `acacia-input-ffi` with its `window` feature.

## Features

- `test-fixtures`: the `acacia_test_window_*` exports the managed test
  suite calls. Off in shipped builds; turned on by `test-fixtures` of
  `acacia-runtime`.

## Testing

- `src/tests/window/`, calling the exports against a test world. Steps:
  `breadth.acacia-window-ffi`, `fast.bindgen-consistency`.
- `dotnet/Acacia/Engine/Tests/WindowClipboardNativeTests.cs` and
  `WindowDesktopNativeTests.cs` await clipboard and file dialog tasks,
  keep-screen-awake and icon calls against the fixture backend, in
  `fast.dotnet-engine-tests`.

## Entry points

- The C exports, called from `Window.cs`, `Window.Clipboard.cs`,
  `Window.FileDialog.cs`, `Window.Monitor.cs` and `Monitors.cs` in
  `dotnet/Acacia/Engine/Window/` and kept linked by `acacia-runtime`
  through `bindings/output/ffi_retain.rs`; `register`, called from
  `crates/acacia-runtime/src/package_ffi.rs`.
