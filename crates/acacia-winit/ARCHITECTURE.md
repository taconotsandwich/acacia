# acacia-winit

The winit backend for `acacia-window`: it owns the event loop, opens and
closes native windows and their GPU surfaces, turns platform events into
window events and input, and drives each redraw of the app.

Package: `acacia-window`. Zone: runtime.

## Responsibilities

- Runs the app inside winit's event loop on desktop, Android, iOS and the
  web, and shuts the app down exactly once when the loop ends.
- Serves the `acacia-window` resources: applies `WindowCommands`, reports
  `WindowEvents`, answers clipboard, accessibility, menu and close
  requests, applies window themes (`WindowTheme`, `ThemeChanged`, and
  dark `NSApplication` appearance on macOS), and applies the cursor.
- Is the one seam between window input frames and `acacia-input`: the
  primary window's frame is replayed into the input queue.
- Keeps all platform vocabulary (winit, AccessKit, muda, copypasta,
  platform keyboard layouts) inside this crate.

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `WinitPlugin`, `run_winit` |
| `event_loop`, `event_loop::runner` | `WinitError`, `AcaciaEvent`, `AcaciaApp`; `run`, `run_android`, `run_web` build the loop and prepare the app |
| `event_loop::handler`, `event_loop::lifecycle`, `event_loop::windows`, `event_loop::app_state` | Platform events, suspend and resume, native window creation and removal, window state updates |
| `event_loop::frame`, `acquisition`, `surface_work`, `frame_timing` | One redraw: surface frames, render, present, surface recovery, frame pacing |
| `window_input` | `FrameSteps` and `run_frame_steps`; gameplay input and text replay; which window captures text and raw motion; on Android and iOS, whose input method is the soft keyboard, it shows exactly while a window captures, and `WindowState`'s `native_touch_osk_active` says so for the engine UI's keyboard |
| `event_loop::input`, `event_loop::pen_and_sensors`, `event_loop::platform_devices` | `WinitInputProvider`, `WinitInputQueue` (dynamic pen and motion sensor devices, change-only pen emission, `MotionSensorBackend` with pause/resume), `KEY_CODES`, touch slots, pen and motion sensor decoding (unified Android accelerometer sign), web sensor permission/probe state machine, and platform bridges (web pen/sensors, Android worker-thread `ASensorManager` sensors, Windows `WM_POINTER*` pen, iOS per-view `UITouch` pen and `CoreMotion` sensors); a key with no physical code that means Enter or types a line break, as a soft keyboard's return key does, is `Keyboard/Enter` |
| `pointer`, `event_loop::pointer` | `pointer_capabilities` of the target platform; cursor grab, icon and image |
| `key_labels` | Key labels from the platform layout (macOS; Linux X11, Wayland, xkb) |
| `menu`, `clipboard`, `monitor`, `monitors`, `display`, `pointer_conventions`, `system_preferences` | Native menus and context menus; `DesktopClipboard`; monitor pixels per inch; the monitors winit lists, read again about once a second since winit sends no event when they change, and reported through `report_monitors` when they differ; `display` carries out `SetFullscreen`, `SetMonitor` and `SetVideoMode`, those of one batch together whatever their order and on the monitors winit lists then, gives a monitor its own mode back when a window leaves it for another, falls back with a warning where the platform cannot (exclusive to borderless, a missing mode to the monitor's own), and writes a window's mode, video mode and monitor from what winit reads back, after each request, on a move, resize or scale change and at each look at the monitors; the user's double-click limits (macOS, Windows, X11 XSETTINGS, KDE `kdeglobals`, GNOME's settings portal, Android `ViewConfiguration`, iOS UIKit), read at start, on resume and when a window gains focus; a thread follows the portal's changes; the web, whose browser keeps them from the page, has the common default; the reader's text size and reduced motion as `SystemPreferences`, read at start, on resume and on focus: Windows text scale and client-area animations, macOS reduced motion, iOS Dynamic Type and reduce motion, Android font scale and animators, the browser's `medium` size and `prefers-reduced-motion`; Linux states neither |
| `accessibility`, `event_loop::accessibility` | AccessKit tree updates (including modality, text runs, text selection and table indices, counts and spans), adapter publishing and action requests (feature `accessibility`) |
| `ios_scene`, `open_files`, `web` | UIKit scene lifecycle; macOS `NSApplicationDelegate` (`application:openURLs:`) feeding `PendingOpenFiles`; canvas, frame pump and web input bridge (mouse, touch, pen, keyboard and user-gesture sensor permission forwarding) |
| `capture`, `frame_timing_report` | PNG capture of one presented frame (feature `frame-capture`); opt-in frame-time summary logging from `LaunchValues` (feature `frame-timing`) |

## Key types

- `WinitPlugin`: inserts `Windows`, `WindowState`, `WindowCommands`,
  `WindowEvents`, `WindowInputFrames`, `NativeWindowHandles`,
  `CurrentRenderWindow` and the platform's `PointerCapabilities`, and
  `WindowMenus` and `WindowAccessibility` when absent. The primary
  window is the one `acacia-window`'s `player_window_descriptor` gives,
  here and when the loop opens it. It does not start the loop.
- `AcaciaApp`: the winit application handler; holds the app, native
  windows, surfaces and per-window `SurfaceWork`.
- `WinitInputProvider`: the `InputProvider` fed from `WinitInputQueue`.
- `SurfaceWork`: a window's render demand and surface state;
  `SurfaceRecovery` says how a surface that gave no frame comes back.
- `WinitError`: event loop, shutdown, OS and GPU failures.

## Flow

`run` adds a `WinitInputProvider` to `PendingInputProviders`, inserts
`CursorState`, and sets a `FrameDemand` waker that sends
`AcaciaEvent::Redraw`. Platform events update window state and append
`WindowEvent`s. A redraw drains them into `WindowInputFrames`, replays
the primary window's frame into the input queue, routes menu shortcuts,
then runs the `FrameSteps`: update, draw (acquire each window's surface
frame, primary first; the first frame runs the render schedule, each
other window draws its own render graph), publish accessibility,
present, and apply window work (window commands including focus, native
menus, cursor). When `AppExit` is already requested before `run` starts
the loop, `run` runs shutdown hooks and returns without creating an
event loop or window.

## Invariants and decisions

1. Window commands an update queues are applied after that frame
   presents: a size or fullscreen change never lands between layout and
   render, and a focused field gets text capture in the same frame.
2. The input provider is added, never set, so `acacia-input`'s gamepad provider survives.
3. Only the focused window with text input enabled captures text; raw
   mouse motion goes only to the focused window holding its cursor.
   The backend attaches key-produced text to its key press, including
   when the physical key is unidentified, and marks IME commits separately.
4. A close request marks the window and reports the event; if
   `WindowCloseRequests` defers it, the window stays. Otherwise closing
   the primary window exits the loop and a secondary is removed.
5. A secondary window stays hidden until its first content frame is
   presented, and `WindowPreparation` can defer that frame.
6. A platform event asks for an update, which asks for the windows it changed. A world whose cameras
   draw has all its windows drawn, the scene going to a frame's first. Render demand survives until
   the window renders. A failed acquire is retried once after recovery, then dropped until more work.
7. A cursor grab falls back from `Locked` to `Confined` to `None` when
   the platform refuses one.
8. A native window opens at its descriptor's size in physical pixels. A
   position names the client area; winit places the frame, so it moves
   by that area's offset. Maximized state is read on set and on resize,
   and size from the platform's resize or its answer to a request.
9. Clipboard exchanges run in order off the event thread, so a slow
   paste never blocks redraw or close handling. A dropped path that is not
   UTF-8 is logged, not reported: scripts take paths as text.
10. Only writing-system keys take labels from the platform layout; every
    other key keeps its US label.
11. A press the platform cancels ends cancelled on every platform. On
    the web the canvas bridge reports the browser's `pointercancel` for
    a mouse or pen, which winit leaves out.
12. A finger is its own touch pointer on every platform. On the web the
    canvas bridge reports each finger to the window, which winit does
    not, from `pointerdown` through `pointerup` or `pointercancel`, at
    the window position winit gives the mouse at the same spot.
13. winit's `suspended`, `resumed` and `memory_warning` set
    `ApplicationLifecycle` and request an update; on iOS, `suspended` and
    `memory_warning` run an unrendered update when the scene is not ready,
    preserving render demand so signals are not lost before resume.

## Dependencies

- `acacia-window`, `acacia-app`, `acacia-ecs`, `acacia-core`,
  `acacia-gpu` (no default features), `acacia-rhi`, `acacia-render`,
  `acacia-input-core` (no default features), `winit`, `thiserror`,
  `tracing`; AccessKit, muda, copypasta, objc2, objc2-app-kit, windows-sys,
  x11-dl, xkbcommon-dl, wayland, zbus, jni and web-sys crates per platform.
- Must not depend on `acacia-runtime` or `acacia` (cycle).
  `dependency_contract`'s `editor_host_is_frontend_neutral` forbids
  `acacia-editor-host` from depending on this crate.
- Dependents: `acacia-runtime` (feature `internal-window`, without
  default features) and `acacia`.

## Features

- `accessibility` (default): AccessKit; `acacia-runtime`'s
  `platform-accessibility` turns it on.
- `x11`, `wayland`, `wayland-decorations` (default): Linux backends,
  turned on by `acacia-runtime`'s `linux-x11`, `linux-wayland` and
  `linux-decorations`.
- `frame-capture`: `ACACIA_CAPTURE_PATH`/`ACACIA_CAPTURE_FRAME` PNG capture (`COPY_SRC`); `gpu.window-frame-capture` builds it.
- `frame-timing`: opt-in frame-time summary logging (`bench.frametiming.{warmup,samples}`); off in shipped builds.

## Testing

- Unit tests in `src/tests/`, mirroring `event_loop`, `pointer`,
  `window_input`, `accessibility` and `capture`.
- `tests/native_lifecycle.rs` (`harness = false`) asserts only when run
  with `--native-window-qa` in a desktop session; no step runs it.
- `examples/multi_window.rs` and `ios_scene_lifecycle.rs` are manual.
- Steps: `fast.window-library`, `fast.window-docs`,
  `gpu.window-frame-capture`; `isolation.runtime-wasm-window-check` and
  `isolation.runtime-android-lint` build it through `acacia-runtime`.
  No breadth step (`NAMED_STEP_PACKAGES`).

## Entry points

- `WinitPlugin` and `run_winit`, added and called by `acacia-runtime`;
  `run_android` and `run_web` on those targets.
- `pointer_capabilities`, also used by `acacia-runtime`'s offscreen
  screen.
