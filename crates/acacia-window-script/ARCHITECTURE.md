# acacia-window-script

The Rust script surface of the window package: `Window`, the twin of the
C# class `Acacia.Engine.Window.Window`. It is a handle to a window by id,
and every read and write runs the `acacia-window` function the C ABI in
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
- Holds no state of its own: a `Window` is a `WindowId`.

## Layout

| Module | Responsibility |
|---|---|
| `window` | `Window`: lookup, creation, getters and setters |
| `window::monitor` | `Window::monitor`, `set_monitor`, `video_mode` and `set_video_mode` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Window`: a `Copy` handle; every member takes the `ScriptCtx`. Getters
  return `None` for a window the game no longer has, and setters return
  `WindowError`.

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

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource` and
   `resource_mut`, which resolve the resource by name. Nothing takes the
   whole `World`, so a plugin image runs the same calls as the host.
2. The context lends one resource for writing at a time, so a write runs
   the engine's check and apply halves one resource after another, in the
   order `acacia_window::engine::write_window` runs them on a `World`.
3. The Rust twin has no `Cursor`: setting a cursor image needs a texture
   handle a script can hold.
4. `size` and `min_size` take a `UVec2` where C# has `WindowSize`, and
   `position` an `IVec2` where C# has `Vector2Int`. `min_size` and
   `position` read `None` for a window without one, as C# reads null.
5. `Window` lives outside `acacia-window` because `acacia-script-host`
   with its `ui` feature depends on `acacia-window` through
   `acacia-ui-mount`, so the window crate cannot depend on it in turn.
6. Only `set_monitor`, `set_video_mode` and `set_mode` to exclusive
   fullscreen read `Monitors`, so a script that asks nothing of a monitor
   declares no access to it. Without `Monitors`, or before a backend
   reports, the request is queued for the backend to settle.

## Dependencies

- `acacia-window` for the window resources, `Monitors`, `VideoMode`,
  `WindowCommand`, `WindowDescriptor`, `WindowError` and the `engine`
  checks and applies;
  `acacia-app` for `WindowMode` and `PresentMode`; `acacia-core` for
  `CursorLockMode`; `acacia-script-host` (`std`) for `ScriptCtx`.
  External: `glam`.
- Dependents: `acacia`, under its `acacia-window` feature.

## Testing

- `src/tests/window.rs` and `src/tests/window_monitor.rs` run each call in
  a `ScriptHarness` with the window resources inserted, and without them.
- Steps: `breadth.acacia-window-script`.

## Entry points

- `script`: `Window`, re-exported by the `window` module of `acacia`.
- The host exposes the resources the calls name in `acacia-runtime`'s
  `build_resource_access_registry`.
