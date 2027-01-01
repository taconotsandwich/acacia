# acacia-window-script

The Rust script surface of the window package: `Window`, the twin of the
C# class `Acacia.Engine.Window.Window`, and `Cursor`, the twin of the C#
class `Cursor`. A `Window` is a handle to a window by id, and every read
and write runs the `acacia-window` function the C ABI in
`acacia-window-ffi` runs.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- `Window::main`, `try_get`, `all` and `create` name the game's windows;
  `create` checks the descriptor with `check_create_window`, then lists
  the window in `Windows` and queues its creation in `WindowCommands`.
- Each getter reads the window through `read_window_state`: its entry in
  `Windows`, or for the main window the `WindowState` resource.
- Each setter builds a `WindowCommand`, checks it with
  `check_window_command`, and applies it with `apply_window_command_state`
  and `apply_window_command_queue`.
- `dropped_files` reads the window's `WindowInputFrame` through
  `read_dropped_files`.
- `read_clipboard_text_async`, `write_clipboard_text_async`,
  `open_file_dialog_async` and `save_file_dialog_async` return
  `acacia_core::Task`s; `keep_screen_awake`/`set_keep_screen_awake` manage
  per-window wake requests, and `set_icon` stages a `TextureRef` in
  `WindowIcons` (or clears to default on `TextureRef::nil()`).
- `Cursor::set_icon` asks for the shape of the main window's pointer:
  of the input system under the `input` feature, of the window without it.
- Under the `input` feature, `Cursor::set_cursor` writes a custom cursor
  `TextureRef` into `CursorState` (or clears both `CursorState` and
  `Input` at once for `TextureRef::nil()`) through `acacia-input`'s
  `check_set_cursor`, `apply_set_cursor` and `clear_cursor_request`
  helpers.
- Holds no state of its own: a `Window` is a `WindowId`, a `Cursor` nothing.

## Layout

| Module | Responsibility |
|---|---|
| `window` | `Window`: lookup, creation, getters and setters |
| `src/window/clipboard.rs` | `Window`'s clipboard reads and writes |
| `src/window/file_dialog.rs` | `Window::open_file_dialog_async` and `save_file_dialog_async` |
| `window::monitor`, `window::screen` | `Window::monitor`, `set_monitor`, `video_mode` and `set_video_mode`; `safe_area`, `display_cutouts`, `orientation`, `allowed_orientations` and `set_allowed_orientations`, which like `keep_screen_awake` reads what the platform applied |
| `cursor` | `Cursor`: the pointer's shape and (under `input`) custom picture |
| `src/script.rs` | Explicit opt-in script API re-exports (`Window`, `Cursor`, and under `input` `CursorError`) |

## Key types

- `Window`: a `Copy` handle; every member takes the `ScriptCtx`. Getters
  return `None` for a closed window, and setters return `WindowError`. A
  clipboard call returns a `Task<_, WindowError>`, which is polled without
  the context.
- `Cursor`: a unit type whose associated functions take the `ScriptCtx`,
  as the C# class is static.

## Flow

1. A setter checks its command against `Windows` and `PointerCapabilities`,
   and one that asks something of a monitor against `Monitors`. A refused
   write changes nothing.
2. The write applies to the window's state, so the rest of the frame
   reads it: for the main window to `WindowState`, then copied into its
   `Windows` entry with `sync_primary_state`; for another window to its
   `Windows` entry.
3. The command is queued in `WindowCommands`, which the backend drains
   after the frame. Cursor visibility and lock read what the platform
   last applied, so they change only once it has.
4. `Cursor::set_icon` in a world with an `Input` checks the shape with
   `acacia_input::engine::check_set_cursor_icon`, posts it with
   `apply_set_cursor_icon`, and withdraws any pending or active picture
   on `CursorState` with `withdraw_cursor_picture`, as the C ABI's
   `acacia_cursor_set_icon` does. The input system weighs it with the
   UI's requests and asks the window. Without the `input` feature, or in
   a world without an `Input`, the shape is a `SetCursorIcon` write to
   the main window by steps 1 to 3.
5. `Cursor::set_cursor` (under `input`) checks the hotspot, `CursorMode`,
   `TextureRef` kind, `PointerCapabilities` and whether the host
   installed a cursor picture resolver with `check_set_cursor`, writes
   `CursorState` with `apply_set_cursor`, and for `TextureRef::nil()`
   clears `Input`'s script cursor request immediately with
   `clear_cursor_request`. The host's `resolve_script_cursor_picture`
   system turns pending texture references into `WindowCursorImage`s
   when the next frame starts, before `input_poll`.

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource` and
   `resource_mut`, which resolve the resource by name. Nothing takes the
   whole `World`, so a plugin image runs the same calls as the host.
2. The context lends one resource for writing at a time, so a write runs
   the engine's check and apply halves one resource after another, in the
   order `acacia_window::engine::write_window` and `acacia_input::engine`
   run them on a `World`.
3. `Cursor` exposes `set_icon` in every build and `set_cursor` under the
   `input` feature (because `acacia-input` owns `CursorState` and cursor
   request arbitration), taking `TextureRef` for texture assets and runtime
   textures. Shapes are `acacia-input-core`'s `CursorIcon`, `Hidden` among
   them: `Window::cursor_visible` reads `WindowState::shows_cursor`, which
   counts the shape with what `Window::set_cursor_visible` asked.
4. `size` and `min_size` take a `Vector2Int` where C# has `WindowSize`. A
   negative side counts as zero, which is refused. `min_size` and
   `position` read `None` for a window without one, as C# reads null.
5. `Window` lives outside `acacia-window` because `acacia-script-host`
   with its `ui` feature depends on `acacia-window` through
   `acacia-ui-mount`, so the window crate cannot depend on it in turn.
6. A clipboard call checks the window, `WindowInputFrames` and
   `WindowCommands` before it begins the request on the frames, so no
   request waits on a frame without its command in the queue. A refused
   call begins nothing.
7. Only `set_monitor`, `set_video_mode` and `set_mode` to exclusive
   fullscreen read `Monitors`, so a script that asks nothing of a monitor
   declares no access to it. Without `Monitors`, or before a backend
   reports, the request is queued for the backend to settle.

## Dependencies

- `acacia-window` for the window resources, `Monitors`, `VideoMode`, the screen
  types, `WindowCommand`, `WindowDescriptor`, `WindowError`, `CursorIcon`,
  `CursorMode` and `engine` helpers; `acacia-app` (`WindowMode`,
  `PresentMode`); `acacia-core` (`CursorLockMode`, `TextureRef`, `Task`);
  `acacia-script-host` (`std`, `ScriptCtx`); `acacia-input` under `input`
  (`Input`, `CursorState`, `CursorError` and cursor helpers); `glam`.
- Dependents: `acacia`, under its `acacia-window` feature.

## Features

- `input`: `Cursor::set_icon` goes through the input system's cursor
  requests, and `Cursor::set_cursor` and `CursorError` are exported. The
  `acacia-input` feature of `acacia` turns it on.

## Testing

- `src/tests/window.rs`, `window_monitor.rs` and `window_screen.rs` run each call
  in a `ScriptHarness` with the window resources inserted, and without them;
  `src/tests/window/clipboard.rs` does so for the clipboard calls, and
  answers their requests as a backend does.
- `src/tests/cursor.rs` sets shapes in a world without an `Input`, and
  under `input` tests shapes beside UI claims and `Cursor::set_cursor` for
  asset and runtime texture references, nil clearing and every refusal.
- Steps: `breadth.acacia-window-script`, and under `input`
  `breadth.acacia-window-script.input`.

## Entry points

- `script`: `Window`, `Cursor`, and under `input` `CursorError`,
  re-exported by the `window` module of `acacia`.
- The host exposes `Windows`, `WindowState`, `WindowCommands`,
  `WindowFileDialogs`, `WindowIcons`, `PointerCapabilities`, `Input` and
  `CursorState` in `acacia-runtime`'s `build_resource_access_registry`.
