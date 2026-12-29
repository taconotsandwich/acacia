# acacia-ui-input

Routes each window's input frame through the UI canvases mounted on it:
hover, pointer capture, focus, keys, text editing, scrolling, popups and
drags, ending in semantic actions and mounted state.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Reads `WindowFramesFeed` directly (with `Input` / `engine::InputState` for gestures, action arbitration, click streaks and prompts) and routes each window's ordered pointer and key steps across its canvases, mounted canvases included.
- Binds each pressed pointer to the element it pressed, and decides what a press, release, drag, wheel or pan means there.
- Drives native controls, text fields (keys, selection, IME claims, clipboard), selects, trees, tables, tabs and split views. A select with `appearance: auto` and no `multiple` opens the OS picker through `WindowMenus` where menus are native, its authored picker elsewhere.
- Publishes semantic actions, pushes UI focus, text-input and modal context claims onto `Input`, and resolves window cursors into `CursorState`.
- Holds what a cancelable event goes on to do while a listener may cancel it, and runs it once none did.
- Carries out platform accessibility requests through the same reducers a pointer and keyboard use.
- Opens the in-engine on-screen keyboard for controller text entry, for a
  UI field or for the game's text sessions (`osk::follow_game_text_input`).

## Layout

| Module | Responsibility |
|---|---|
| `src/system.rs` | `ensure_ui_actions_enabled`, `ui_input_system`, `publish_ui_context_claims` |
| `src/frame_builder.rs`, `src/captured_controls.rs`, `src/input_types.rs` | converts `WindowFramesFeed` into ordered pointer/key steps via `Input` (`engine::InputState`, or a local fallback when absent), without the keys and mouse buttons a rebind captured and still holds |
| `src/prompt.rs` | `ui_input_prompt_sync_system`, `sync_instance_prompts`: resolves `<kbd acacia-input-action>` labels and glyphs from `Input` (`engine::InputState`) |
| `src/routing.rs`, `src/dispatch.rs`, `src/hit_test.rs` | one window's ordered steps across its canvases, at the positions and targets `acacia-ui-mount`'s `systems::window_hit` reads; click targets |
| `src/capture.rs` | `UIPointerCapture`: the element entity each pressed pointer belongs to, and whether its press asked for a context menu and stayed within the drag slop |
| `src/reduce.rs`, `src/publish.rs` | the shared state changes and published actions; button/`command`/`commandfor` activation resolves through the nearest activatable ancestor (a custom command's id hashes it with its `--`) while `click` targets the clicked child and bubbles, a label's then fires at its control; keys activate with a synthetic `click` (a link on Enter, a button on Enter down or Space up); a submit button reports `submit` at its form, a reset button reports `reset` at it and then resets it, and Enter in a single-line field submits implicitly |
| `src/default_action.rs`, `src/dispatch/key_defaults.rs` | drain listeners and click-family continuations between steps; publish keys before applying their defaults |
| `src/navigate.rs` | focus movement from `UI/Navigate` (arrows, Tab and gamepad) |
| `src/field_input.rs`, `src/text_edit.rs`, `src/clipboard.rs` | text field keys, IME claims, copy, cut and paste |
| `src/select.rs`, `src/picker.rs`, `src/date_field.rs`, `src/file.rs`, `src/collection.rs`, `src/tree.rs`, `src/panels.rs`, `src/split.rs` | selects; input pickers (activating a color or date-like input opens or closes its picker; a press on the input is no press away from it; in a color picker a pointer drags the colour area and strips and the arrows and Page Up/Down step the colour, each pick an `input`); date-like inputs (`date_field.rs`: closed, the arrows move between and step segments, digits fill and Backspace or Delete empty one, Alt with Up or Down opens; open, the arrows and Page Up/Down move through the calendar or step the time column and Enter or a click on a cell picks; each edit that changes the value is `input` then `change`); file inputs (`file.rs`: activating one asks its window's `WindowFileDialogs` for a dialog where a host shows them, and the answer is `input` then `change` for new files, `cancel` otherwise); collections, trees, tabs, split views |
| `src/scrolling.rs`, `src/drag.rs` | wheel, pan, scrollbar and key scrolling; drag and drop |
| `src/popup.rs` | which popup owns the pointer and what closes one; the close request a `<dialog>` hears as `cancel`; the hint shown after resting on an `interestfor` invoker or an element with `title`, or keyboard focus on an `interestfor` invoker; the `command` event a built-in command fires at its target before it runs; the authored context menu raised after `contextmenu` |
| `src/window.rs`, `src/cancel.rs`, `src/platform.rs` | cursor requests; what a window losing focus lets go of; `ui_accessibility_action_system` |
| `src/osk.rs`, `src/osk_layout.rs` | `UIOnScreenKeyboard` and its programmatic `NodeAsset` layouts |

## Key types

- `ui_input_system`: the one routing pass per frame; `ui_event_dispatch_system` drains pending events and defaults.
- `UIPointerCapture`: pointer to element bindings while pressed.
- `UIOnScreenKeyboard`: the open on-screen keyboard per window, the owner
  it types for, and the newest game text session it opened for.

## Flow

1. `ui_accessibility_action_system` applies what a platform client asked while the previous frame was shown.
2. `ui_input_system` releases stale captures, settles focus, applies native select answers, reads `WindowFramesFeed` and `UITextEditQueue`, routes each window in the order `acacia-ui-mount` gives, opens or closes the on-screen keyboard for the keys the windows took and for the game's text sessions, applies queued text-edit commands to the focused field, states the UI's claim on each window's text input, updates context claims and window cursors, then serves file inputs' file dialogs.
3. Input drains listeners after native select and file answers and between routing steps. In `LateUpdate`, event dispatch runs after popup state and again after cursor work. The text input claims, context claims, prompts and cursors refresh after layout. `text_edit::claim_text_input` reads the claim from the focused fields as they stand, not from routing, so it follows what a script does to a field in a frame without window input, and a window that lost its last canvas holds none.

## Invariants and decisions

1. Input arrives directly from `WindowFramesFeed` and `Input` (`engine::InputState`, with a local fallback tracker when `Input` is absent). The crate links `acacia-input` with `default-features = false` so `acacia-runtime` controls `gamepad` and `action-maps`.
2. The UI claims cursor ownership through `InputState::resolve_window_cursors` into `CursorState`; `cursor: auto` over anything but a splitter leaves the cursor to lower-priority contexts.
3. Capture is per pointer, not per canvas: a pressed pointer reports to the
   element it pressed until it lifts or ends in `pointercancel`. A press
   stops at the first canvas where it reaches something, a scrollbar or a
   disabled control included, so no canvas behind binds it.
4. A pointer, a key and an accessibility client end in the same
   reducers, text selection included, so a client cannot change what an
   ordinary interaction cannot. Node ids and text run positions resolve
   through `acacia-ui-mount`'s opaque table to generation-checked
   `Entity` handles; retired ids, inert nodes and a modal popup's
   background take no request.
5. The modal rule is read in one place, `src/popup.rs` over the reach
   `systems::window_hit` gives: a menu takes the press that closes it and
   never takes hover; a modal dialog takes everything on every canvas of
   its window, with presses on its `::backdrop` targeting the `<dialog>`
   element and light-dismissing `closedby="any"` when outside the dialog's
   own box. Escape routes once, to the top surface, in order: an active
   IME composition on a focused text field, then a dismissable dialog or
   popover, then a focused text field cancel. Escape, a press away, a
   cancel button and `request-close` ask a `<dialog>` to close: it hears
   `cancel`, and closes unless a listener refuses. `closedby` is read when
   it is asked. A popover closes on Escape or a press away unasked.
6. `aria-keyshortcuts` is an accessibility and display label only; it
   executes no commands. Focus navigation (arrows and Tab) routes
   through `UI/Navigate`.
7. A drop target accepts only the kinds its `acacia-drop` lists, split on
   ASCII whitespace as HTML splits a set of space-separated tokens.
8. A clipboard read is a request answered on a later frame; a window
   losing focus stops composing and drops a pending paste, and its
   pointers stay held until release or cancel.
9. Scroll offsets are asked of `acacia-ui-mount`'s scroll module; this
   crate has no scroll policy of its own.
10. The on-screen keyboard opens only while the player is on a controller
    (the input's active device kind, which follows the device pressed
    last) and the platform's own soft keyboard is not showing
    (`native_touch_osk_active`): for a field, when the controller
    activates it; for the game, once for each text session that becomes
    the newest while no UI field on the primary window has focus, in the
    layout for the kind of text that session asks for, and it closes when
    the last session ends. A field's value takes the draft on Done; the
    game's sessions read the draft as the keyboard composition, take it as
    committed text and read a submit on Done, and read a cancel on Cancel,
    through `InputState`'s raw keyboard, so Rust and C# sessions read it
    alike. The UI claims it open for the game (`osk_types_for_game`), so
    the poll leaves it the Enter and Escape it takes. Its layouts are built
    as `NodeAsset`s in `src/osk_layout.rs`, without `acacia-ui-compiler`.
11. A native select picker is one `WindowMenus` context request, anchored
    at the select's bottom-left in logical window units, with one item
    per eligible option keyed by its selection key. Its answer is taken
    by id in `EarlyUpdate`, before scripts drain a window's other
    context results: a choice selects the option and publishes `change`,
    and a dismissal only clears the select's active option.
12. Shift-range selection rules live in `src/collection.rs`; the anchor
    lives on `MountedUIInstance` (`selection_anchor`). Input passes read
    mounted element entities through `UIWorldViews` / `UITreeView` and
    mutate them through `MountedUIInstance` helpers over ECS components
    (`UIControlState`, `UIPartStyles`, `UIElement`), notifying relational
    selector readers; event listeners dispatch up the ECS `Parent` chain
    through `acacia-ui-mount`'s dispatch queue.
13. Events keep the browser's order: hover leaves innermost-first and
    enters outermost-first; `dblclick` takes the platform's click limits;
    `wheel` precedes scrolling; `contextmenu` follows the release of a
    press within the drag slop; `dragenter` precedes `dragleave`; an edit
    fires `input` and its commit `change`, before `blur` or `submit`.
14. Markup is a passive record listener. Authored key claims contribute to
    gameplay input arbitration. A canceled keydown skips its step's
    defaults and key-produced text. Independent commits still apply.
    Click-family defaults continue in the input pass, and a canceled
    click restores preactivation state.

## Dependencies

- `acacia-ui-mount` (mounted state, focus, scroll, hit test, `UITextEditQueue`), `acacia-ui-api`, `acacia-ui-core`, `acacia-ui-style`, `acacia-ui-layout`, `acacia-text`, `acacia-ui-controls`, `acacia-ui-paint`, `acacia-render` (`resolve_rgba8_pixels` for cursor pictures), `acacia-node`, `acacia-input` (`default-features = false`), `acacia-input-core`, `acacia-app`, `acacia-ecs`, `acacia-events`, `acacia-window`, `acacia-image`, `acacia-loader`, `acacia-core`, `uuid`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in `dependency_contract`).
- Dependents: `acacia-ui`; `acacia-tween` (`test-fixtures`) optionally; `acacia-input-editor` and `acacia-test-host` in tests.

## Features

- `test-support`: exposes `test_support` (fixtures per interaction) with `acacia-input` action maps and
  `acacia-ui-mount/test-support`; turned on by the `acacia-ui` dev-dependency and `acacia-tween`'s `test-fixtures`.

## Testing

- `src/tests/lib/`: one file per interaction (frame builder, pointer capture,
  hover, focus scopes, key order and repeat, text input, IME, clipboard,
  text input claims, scrolling, popups, drag, the on-screen keyboard for a
  field and for a game text session, canceled defaults and more);
  `mounted_wheel.rs` mounts a canvas at a host element without paint;
  `select_keys.rs` and `split_drag.rs` drive a select and a splitter.
- Routing is tested here, not only through `acacia-ui`, so the crate's
  mutation sample is caught by its own tests: `breadth.acacia-ui-input`.

## Entry points

- `ensure_ui_actions_enabled`, `ui_input_system` and `ui_accessibility_action_system` in `EarlyUpdate`, and `ui_input_prompt_sync_system`, `ui_event_dispatch_system` and `publish_ui_context_claims` in `LateUpdate`, scheduled by `crates/acacia-ui/src/plugin.rs` (which also registers `sync_instance_prompts` via `UIPromptSync`).
