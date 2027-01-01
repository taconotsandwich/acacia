# acacia-window

The platform-neutral window model: window ids and state, the commands a
game queues for its windows, the events a backend reports, and the input
frame each window folds from those events. It opens no window itself;
`acacia-winit` is the backend that serves it.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- Owns the window resources every backend and consumer shares:
  `Windows`, `WindowState`, `WindowCommands`, `WindowEvents`,
  `WindowInputFrames`, and the exchanges a backend answers (clipboard,
  accessibility, menus, file dialogs, close requests, preparation, text
  input claims, cursor).
- Keeps one per-window input model that UI routing and gameplay input
  both read, and hands it to `acacia-input-core`'s window-neutral
  `WindowFramesFeed` through `sync_window_input_feed`.
- Holds no platform code and no event loop (`#![forbid(unsafe_code)]`);
  native windows appear only as `raw-window-handle` traits.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `WindowTheme`, `WindowSize`, `WindowDescriptor`, `WindowState`, `WindowSafeArea`, `Windows`, `WindowEvent`, `WindowEventKind`, `WindowEvents`, `CurrentRenderWindow`, `IS_HEADLESS_BUILD` |
| `commands` | `WindowCommand` and the `WindowCommands` queue, with per-window helpers such as `create_for` |
| `input`, `src/input/pointer.rs` | `WindowInputFrame` per window: pointers, held keys and buttons, edges, wheel, text, clipboard results; `sync_window_input_feed`; `advance_window_input_frames`, which begins a frame for a host with no platform event loop |
| `text`, `text_claims` | `WindowTextEvent` and `WindowComposition`; `TextInputClaims` between UI fields and the game, each claim asking for an `acacia-input-core` `TextInputPurpose` |
| `cursor` | `CursorIcon`, `CursorMode`, `PointerCapabilities` checks, and the bridge from `acacia-input-core`'s `CursorState` to window commands |
| `clipboard`, `src/clipboard/task.rs` | `WindowClipboardRequestId`, `WindowClipboardOutcome`, `WindowClipboardResult`; `task`: the `acacia_core::Task` a script's exchange ends, begun by `check_clipboard_window` and `apply_read_clipboard_text` or `apply_write_clipboard_text`, and by `read_window_clipboard_text` and `write_window_clipboard_text`, which run them on a `World` |
| `accessibility` | `WindowAccessibility`: trees (including text runs, text selection, dialog modality and table cell slots and spans) producers publish, the updates and action requests a backend takes |
| `menu`, `src/menu/context.rs` | `WindowMenus`: menu bars, shortcuts, context menus (`WindowContextMenuError`) and the actions they activate |
| `file_dialog` | `WindowFileDialogs`, `FileDialogFilter`, `FileDialogOptions`, `WindowFileDialogMode`, `WindowFileDialogRequest`, `WindowFileDialogResult`, `WindowFileDialogError`, and script file-dialog tasks (`open_window_file_dialog`, `save_window_file_dialog`) |
| `icon` | `WindowIconImage`, `WindowIcons`, and `check_set_window_icon` / `apply_set_window_icon` / `set_window_icon` |
| `close`, `preparation`, `system_preferences` | `WindowCloseRequests`; `WindowPreparation`, the readiness checks a window waits on before it shows; `SystemPreferences`, the reader's system-wide text scale and reduced motion as the backend reads them (`None`: not reported) |
| `coordinates`, `logical_sizes` | `WindowState::point_to`, a point from one window into another; `LogicalSizes`, the minimum, maximum and opening size a tool names in logical pixels, which `keep_logical_sizes` holds each tracked window to at its own scale factor; the opening size is owed until the window has it or is resized, since a window manager that maximizes late ignores a size asked for before |
| `player` | The window a project's `PlayerSettings` describe: `player_window_descriptor`; `apply_player_settings`, which every host calls once the settings are loaded, so a game reads the same window whether or not one opens for it; `reset_player_cursor`; `record_primary_pointer` |
| `monitors`, `monitor_writes` | `Monitors`: the `MonitorInfo` list a backend reports through `report_monitors`, each with the `VideoMode`s it can switch to; `MonitorsChangedEvent`, sent with the engine event `MONITORS_CHANGED` when the list changes. `monitor_writes`: what `check_window_command` asks of the list for `SetMonitor`, `SetVideoMode` and exclusive `SetFullscreen`, which before the first report is nothing, so a choice made while the startup world attaches is queued for the backend to settle; and the request as `WindowState` records it until the backend writes what the platform did |
| `native`, `open_files` | `NativeWindow`, `NativeWindowHandle`, `NativeWindowHandles`; `PendingOpenFiles` FIFO queue of OS open-file requests |
| `orientation` | `ScreenOrientation`, named by where the device's top edge points; the `ScreenOrientations` bit set a window allows; `orientation_of_size`, the orientation of a window whose platform reports none, and `orientations_of` |
| `injection` | `window_events`: injected input as window events (feature `input-injection`) |
| `native_dialogs` | `PendingNativeDialog`, `ActiveNativeDialog`, `dialog_parent_handle` over `rfd`, and `serve_file_dialogs` for open and save `WindowFileDialogs` requests (feature `native-dialogs`, desktop targets) |
| `writes` | `WindowError`, the one error of windows, the cursor, the clipboard and file dialogs, and `window_error_code`, its C ABI number; `read_window_state` and `window_ids`; `check_window_command` and `check_create_window`, pure, with their infallible `apply_*` halves and `*_values` checks; `write_window` and `create_window` |
| `engine`, `script` | `engine`: writes, clipboard, file-dialog and icon helpers, `install_native_file_dialogs`, `advance_window_input_frames`, `report_monitors`, `PendingOpenFiles`, `validate_window_descriptor_pointer`, `player`, `logical_sizes`, the `orientation` helpers; `script`: `WindowDescriptor`, `WindowError`, `WindowId`, `WindowTheme`, `WindowSafeArea`, `ScreenOrientation`, `ScreenOrientations`, `CursorIcon`, `CursorMode`, `FileDialogFilter`, `FileDialogOptions`, `Monitors`, `MonitorInfo`, `MonitorsChangedEvent`, `VideoMode` |

## Key types

- `Windows`: every window's `WindowState`, keyed by `acacia-core`'s `WindowId`;
  `WindowId::PRIMARY` is 0. `WindowState` is also kept as its own
  resource for the primary window; `sync_primary_state` copies it in.
- `WindowCommands`: what the game asks of a window (create, title, size,
  min/max size, position, maximize, theme, fullscreen, present mode, cursor,
  text input, clipboard, keep screen awake, allowed orientations, icon,
  attention, focus, close).
- `WindowEvents`: what the backend reports; drained at the frame
  boundary into `WindowInputFrames`.
- `WindowInputFrames`: one retained `WindowInputFrame` per window that
  reported input, files dropped on it among them.
- `TextInputClaims`: who wants text input on a window, `TextInputOwner`
  `UI` or `Game`; `claim_text_input` updates the window state at once and
  queues only changes.
- `WindowAccessibility`: `publish` keeps the last tree per window and
  hands the backend only the difference.

## Flow

The backend appends `WindowEvent`s as the platform reports them. At the
frame boundary it calls `WindowInputFrames::begin_frame`, then `ingest`
for each drained event. Systems read the frames (`sync_window_input_feed`
copies them with each window's scale, and the platform's
`WindowDoubleClickConfig` the backend sets, into `WindowFramesFeed` for
`acacia-input`), queue `WindowCommand`s, and the backend applies the
queue after the frame presents. Hosts without a platform window drive
the same frames through `drive_pointer`, `drive_ray_pointer` and
`drive_wheel`, or begin each with `advance_window_input_frames`.

## Invariants and decisions

1. Positions, sizes and size bounds are physical pixels, as the
   platform reports them; a consumer that knows the window's scale
   converts them, and `logical_sizes` does so for a tool's own sizes.
2. An event folds only into its own window's frame. Resize, minimize, close
   and `ScreenChanged` carry no input fact and never create a frame; a clipboard
   answer or pointer leave only updates a frame that exists.
3. `begin_frame` drops edges and accumulations and keeps held state.
   Key sequences order presses and releases. A press of a key already held
   is a `repeat` and makes no transition. Key text preserves IME preedit.
4. Focus loss releases held keys in the same frame, as key transitions
   with `focus_lost_cancel`. A held pointer press stays held, since the
   platform reports its release, unless the pointer left the window,
   which cancels it as `PointerCancel` does: its button edges are
   `canceled`, never releases.
5. Clipboard requests stay pending on the asking window's frame until answered; focus loss abandons them, and
   request ids are unique across windows. A script's task ends with the answer, on focus loss, when the frame goes,
   or by itself after `ANSWER_TIMEOUT` of real time, since a host may never answer, nor begin another frame.
6. `Windows::remove` refuses the primary window, and `Windows::create`
   allocates an id above every one it has given out or lists, never 0, so
   a closed window's id names no other window.
7. `CursorIcon::Hidden` is a shape. `WindowState::shows_cursor` alone says
   whether a cursor shows: the window is asked to, and its shape is another.
8. A focused UI field's caret area and purpose win over the game's claim
   on the same window; the game's area stands only while no field has
   focus.
9. `WindowPreparation` checks only inspect published state and must
   never wait; a successful first present releases the window for
   showing.
10. A context menu result belongs to the request that opened it; a replaced
    request answers `Ok(None)`, and `take_context_result` takes by id.
11. A window shows one file dialog at a time across open, save and UI file
    inputs (`FileDialogBusy`); `native` off returns `FileDialogUnavailable`;
    `remove_window` or drop settles tasks with `UnknownWindow`; non-UTF-8
    paths return `InvalidFileDialogPath`.
12. C ABI and `acacia-window-script` share `check_*`/`apply_*`; `keep_screen_awake` and `allowed_orientations` report only backend-applied state.
13. `safe_area` and `display_cutouts` are physical pixels from the window's top-left corner, written by the backend, which reports one
    `ScreenChanged` per change of them or of the orientation; `WindowState::orientation` falls back to the window's shape.

## Dependencies

- `acacia-input-core` (cursor, pointer capabilities, `WindowFramesFeed`),
  `acacia-app`, `acacia-ecs`, `acacia-core` (`WindowId`),
  `acacia-events`, `raw-window-handle`, `thiserror`, `tracing`, `web-time`; optional `acacia-input` and `rfd`.
- Must not depend on `acacia-winit`, `acacia-runtime` or any of its
  dependents: they depend on it, so that would be a cycle.
- Dependents include `acacia-winit`, `acacia-window-ffi`,
  `acacia-window-script`, `acacia-window-editor`, `acacia-runtime`,
  `acacia`, `acacia-ui`, `acacia-input-ffi` and `acacia-editor-app`.

## Features

- `server`: sets `IS_HEADLESS_BUILD`; enabled by `acacia-runtime/server`.
- `input-injection`: `injection` module (`acacia-input-editor`, `acacia-test-host/input`).
- `native-dialogs`: desktop `rfd` file dialogs (enabled by desktop client compositions `acacia-runtime/native-dialogs`, `acacia-editor-app`, `acacia-launcher-app`; off for server, web and mobile).

## Testing

- Unit tests in `src/tests/`, a module per area; `src/tests/injection/`
  builds only with `input-injection`.
- Step: `breadth.acacia-window`; `isolation.runtime-wasm-window-check`
  and `isolation.runtime-android-lint` build it for wasm32 and Android
  through `acacia-runtime`.

## Entry points

- No plugin: `acacia-winit`'s `WinitPlugin` inserts resources; `acacia-ui` adds `sync_window_input_feed` and `sync_input_cursor_commands`.
- `claim_text_input` (`acacia-ui-input`, `acacia-input-ffi`); `keep_logical_sizes`, `install_native_file_dialogs` and `native_dialogs::serve_file_dialogs`; `script` re-exports `WindowDescriptor`, `WindowError`, `WindowId`, `WindowTheme`, `WindowSafeArea`, `ScreenOrientation`, `ScreenOrientations`, `CursorIcon`, `CursorMode`, `FileDialogFilter`, `FileDialogOptions`, `Monitors`, `MonitorInfo`, `MonitorsChangedEvent`, `VideoMode`.
