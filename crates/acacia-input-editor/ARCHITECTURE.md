# acacia-input-editor

The input package's editor: play input and the play input debugger in the
play child, and control scheme settings, play key checks, key labels and
gamepads in the editor.

Package: `acacia-input`. Zone: tooling.

## Responsibilities

- Delivers what the editor sends a play session to the game through the
  production input provider, one frame at a time.
- Reports a session's input state (devices, users, schemes, actions,
  contexts, managed handlers) to the play input debugger.
- Drops the cursor a session's scripts ask for once a reload commits
  (leaving it alone when a reload is refused), and a request that hides
  it when the editor frees the game's cursor.
- Edits the control schemes in the input project settings.
- Reads the machine's gamepads and the keyboard's labels for Play.

## Layout

| Module | Responsibility |
|---|---|
| `play`, `src/play/debugger.rs` | The `Input` `PlaySessionExtension`: installs the input queue, applies `PendingInput` each frame, maps `PlayInput`, builds `PlayInputState` |
| `control_schemes` | `CONTROL_SCHEMES`, a `SettingsTableEditor` over the `[input.schemes.<name>]` tables of the project's "settings/project/input.acaciadata" |
| `play_gamepads` | `PlayGamepads`, a `PlayInputPump` that forwards gilrs pads to the session |
| `play_key_labels` | The "editor_key_labels" system sending the keyboard's labels with `set_play_key_labels` |
| `play_keys` | `PlayKeyCheck` over `validate_key` |

## Key types

- `PlayGamepads`: a provider polled in the editor process; held buttons
  and axes are tracked per pad so a disconnect releases them in the game,
  and events buffered while stopped are discarded on Play entry.
  It reads through `GilrsProvider::without_haptics`: Play sends no rumble
  back, so no gilrs force feedback thread runs for it.
- `PendingInput`: the session's held keys, buttons, axes and events,
  applied to the `InputQueue` provider before each frame.

## Flow

The editor's `PlayInput` commands land in the session's `PendingInput`.
Before each frame, `apply_pending_input` applies it to the `InputQueue`
that `install_input_resource` added to `Input` (`engine::InputState`), then reports the
same events to `WindowInputFrames` so UI routing sees them, and finishes
the pending frame. `input_poll` reads the queue like any other provider.

Key-produced text reaches the window feed beside its owning press.

## Invariants and decisions

1. Play input reaches the game as provider events through `InputQueue`,
   so it runs the same poll, bindings and UI routing as device input;
   nothing writes input state directly.
2. The play child opens no devices, so the editor reads the pads, and a
   pad reaches the game whatever has focus in the editor.
3. Exactly one control scheme has `default = true` once any is declared,
   and each scheme is its own table, in the order the `ControlSchemes`
   generator reads. A scheme keeps its name, since its id, bindings and
   scripts hang on it.
4. Key names sent to a session must be keyboard controls the input
   package declares (`validate_key`).
5. The input resource is installed only for sessions with scripts or an
   existing `Input`.
6. The window's own events reach the game with the play input, before each
   frame. The play child reaches no clipboard, so a script's clipboard task
   ends as unavailable in the frame after the request.

## Dependencies

- Always: `acacia-input` (defaults disabled), `acacia-editor-play`,
  `acacia-editor-protocol`, `acacia-app`, `acacia-ecs`.
- `runtime`: `acacia-editor-runtime`, `acacia-runtime` (`scripting`, for
  `managed_input_handlers`), `acacia-window` (`input-injection`).
- `host`: `acacia-editor`, `acacia-editor-host`, `acacia-core`,
  `toml_edit`, `tracing`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-play-child`.

## Features

- `runtime`: the play session extension; `acacia-play-child` turns it on.
- `input-maps` adds actions, users and trace data to the debugger and
  enables managed action exports through the runtime.
- `gamepad` enables polling and accepts forwarded gamepad input in Play.
- `project-tests`: `queue_test_input`, which queues test commands through
  `acacia-test-host` and reports frames through it; `acacia-play-child`
  `project-tests` turns it on.
- `host`: control schemes, play keys, key labels and gamepads;
  `acacia-editor-app` and `acacia-editor-cli` turn it on.

## Testing

- `src/tests/`, a file per module; `src/tests/play/` covers clipboard,
  clock, cursor, debugger, edges, hydration, viewport and `project_tests`.
- Steps: `breadth.acacia-input-editor` (`runtime`, `host`, import-worker
  fixture), `fast.test-framework-ui`, which runs
  `play::tests::project_tests` by name.

## Entry points

- `register`, called by the editor app, editor CLI and play child
  registries.
- `PlayGamepads::system`, from `crates/acacia-editor-app/src/services.rs`.
- `play_key_labels::install`, from `crates/acacia-editor-app/src/lib.rs`.
