# acacia-window-editor

The window package's part in a play session: it tells the editor which
cursor and text input the game asks its window for, so the Game View
can hold them, and frees the game's cursor when the editor asks.

Package: `acacia-window`. Zone: tooling.

## Responsibilities

- Registers a `PlaySessionExtension` that reads the game's primary
  `WindowState` and reports it as `PlayCursor` and `PlayTextInput`.
- Applies the editor's `PlayInput::FreeCursor`, and resets the cursor
  before a script reload, as the game's window would.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `play` | `Window`, the `PlaySessionExtension` |
| `cursor` | `requested`, `free`, `reset`, and `record`, which applies pointer commands to the window state |
| `text_input` | `requested`: whether the game takes text, and its candidate area |

## Key types

- `Window`: the extension; `send_input` handles `FreeCursor`, `cursor`
  and `text_input` report, `before_script_reload` resets the cursor.

## Invariants and decisions

1. The editor's cursor changes go through `record_pointer_command` on
   both the `Windows` entry and the `WindowState` resource, then
   `report_input_cursor`, so the game reads the same cursor through its
   window and through the input API.
2. A `CursorIcon::Hidden` request reaches the editor as `Default`: the
   visibility flag already hides it, and the arrow is what shows again.
3. A reload gives the game a cursor as a fresh window has one: default
   icon, not grabbed, visible.
4. The candidate area is sent as fractions of the window size, and not
   at all while the window has no size.
5. Without window state the editor gets the default `PlayCursor` and no
   text input.

## Dependencies

- `acacia-window`, `acacia-editor-play`, `acacia-editor-protocol`,
  `acacia-app`, `acacia-ecs`, `acacia-core`; `acacia-editor-runtime`
  with `runtime`.
- Dev: `acacia-editor-runtime` (`test-support`), `acacia-runtime`
  (`scripting`) for a managed reload stand-in, `acacia-scripting-core`.
- Linked by `acacia-play-child`, `acacia-editor-app` and
  `acacia-acceptance`.

## Features

- `runtime`: the play session extension; without it `register` adds
  nothing. `acacia-play-child` and `acacia-acceptance` turn it on;
  `acacia-editor-app` links the crate without it.

## Testing

- `src/tests/play/`, driving a `RuntimePlayBackend` session through the
  cursor, free, reload and text input paths.
- Step: `breadth.acacia-window-editor` (`--features runtime`).

## Entry points

- `register`, called from `crates/acacia-play-child/src/package_editors.rs`,
  `crates/acacia-editor-app/src/package_editors.rs` and
  `acacia-acceptance`.
