# acacia-ui-input

Routes each window's input frame through the UI canvases mounted on it:
hover, pointer capture, focus, keys, text editing, scrolling, popups,
drags and shortcuts, ending in semantic actions and mounted state.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Reads `UiInputWindowFrame`s from `UiInputPort` and routes their ordered pointer and key steps across a window's canvases, mounted canvases included.
- Binds each pressed pointer to the element it pressed, and decides what a press, release, drag, wheel or pan means there.
- Drives native controls, text fields (keys, selection, IME claims,
  clipboard), selects, trees, tables, tabs and split views. A select with
  `appearance: auto` and no `multiple` opens the OS picker through
  `WindowMenus` where menus are native, its authored picker elsewhere.
- Publishes semantic actions and reports focus, text input, modal state and cursor requests back onto the port as `UiWindowReport`s.
- Holds what a cancelable event goes on to do while a listener may cancel it, and runs it once none did.
- Carries out platform accessibility requests through the same reducers a pointer and keyboard use.
- Opens the in-engine on-screen keyboard for controller text entry.

## Layout

| Module | Responsibility |
|---|---|
| `src/system.rs` | `ui_input_system`, `publish_ui_context_claims` |
| `src/routing.rs`, `src/dispatch.rs`, `src/hit_test.rs` | one window's ordered steps across its canvases, at the positions and targets `acacia-ui-mount`'s `systems::window_hit` reads; click targets |
| `src/capture.rs` | `UiPointerCapture`: the element each pressed pointer belongs to, and whether its press asked for a context menu and stayed within the drag slop |
| `src/reduce.rs`, `src/publish.rs` | the shared state changes (`::slider-thumb` hover/active part states) and published actions; button/`command`/`commandfor` activation resolves through the nearest activatable ancestor (a custom command's id hashes it with its `--`) while `click` targets the clicked child and bubbles, a label's then fires at its control; keys activate with a synthetic `click` (a link on Enter, a button on Enter down or Space up); a submit button reports `submit` at its form, a reset button reports `reset` at it and then resets it, and Enter in a single-line field submits implicitly |
| `src/default_action.rs` | `ui_default_action_system`; holding a cancelable event's default (a click's activation, with its checkbox or radio changed as it is dispatched, a reset, a built-in command, a popup's submission, what keys activate, submit, type or edit, what assistive technology's click activates) and running it, or putting the click's change back when canceled |
| `src/navigate.rs`, `src/shortcut.rs` | focus movement from keys, `aria-keyshortcuts` chords |
| `src/field_input.rs`, `src/text_edit.rs`, `src/clipboard.rs` | text field keys, IME claims, copy, cut and paste |
| `src/select.rs`, `src/picker.rs`, `src/date_field.rs`, `src/file.rs`, `src/collection.rs`, `src/tree.rs`, `src/panels.rs`, `src/split.rs` | selects; input pickers (activating a color or date-like input opens or closes its picker; a press on the input is no press away from it; in a color picker a pointer drags the colour area and strips and the arrows and Page Up/Down step the colour, each pick an `input`); date-like inputs (`date_field.rs`: closed, the arrows move between and step segments, digits fill and Backspace or Delete empty one, Alt with Up or Down opens; open, the arrows and Page Up/Down move through the calendar or step the time column and Enter or a click on a cell picks; each edit that changes the value is `input` then `change`); file inputs (`file.rs`: activating one asks its window's `WindowFileDialogs` for a dialog where a host shows them, and the answer is `input` then `change` for new files, `cancel` otherwise); collections, trees, tabs, split views |
| `src/scrolling.rs`, `src/drag.rs` | wheel, pan, scrollbar and key scrolling; drag and drop |
| `src/popup.rs` | which popup owns the pointer and what closes one; the hint shown after resting on an `interestfor` invoker or an element with `title`, or keyboard focus on an `interestfor` invoker; the `command` event a built-in command fires at its target before it runs; the authored context menu raised after `contextmenu` |
| `src/window.rs`, `src/cancel.rs`, `src/platform.rs` | cursor requests; what a window losing focus lets go of; `ui_accessibility_action_system` |
| `src/osk.rs`, `build.rs` | `UiOnScreenKeyboard` and its compiled layouts |

## Key types

- `ui_input_system`: the one routing pass per frame; `ui_default_action_system` runs the defaults it held.
- `UiPointerCapture`: pointer to element bindings while pressed.
- `UiOnScreenKeyboard`: the open on-screen keyboard per window.

## Flow

1. `ui_accessibility_action_system` applies what a platform client
   asked while the previous frame was shown.
2. `ui_input_system` releases stale captures, settles focus, applies
   native select answers, takes the port's frames and queued
   `pending_text_edits`, routes each window in the order `acacia-ui-mount`
   gives, applies pending text-edit commands to the focused field, writes
   the window reports back, then serves file inputs' file dialogs.
3. In `LateUpdate`, after script commands, `ui_default_action_system` runs
   held defaults no listener canceled; `publish_ui_context_claims` refreshes
   context claims after scripts, popups and layout changed focus.

## Invariants and decisions

1. Input arrives only through `UiInputPort`; the crate reads no device
   and links `acacia-input` only under `test-support`.
2. The UI never writes window cursor commands. It claims cursor
   ownership in its report, and `cursor: auto` over anything but a
   splitter leaves the cursor to lower-priority contexts.
3. Capture is per pointer, not per canvas: a pressed pointer reports to the
   element it pressed until it lifts or ends in `pointercancel`. A press
   stops at the first canvas where it reaches something, a scrollbar or a
   disabled control included, so no canvas behind binds it.
4. A pointer, a key and an accessibility client end in the same
   reducers, text selection included, so a client cannot change what an
   ordinary interaction cannot. Node ids and text run positions resolve
   through `acacia-ui-mount`'s opaque table to generation-checked
   `UiElementId` handles; retired ids, inert nodes and a modal popup's
   background take no request.
5. The modal rule is read in one place, `src/popup.rs` over the reach
   `systems::window_hit` gives: a menu takes the press that closes it and
   never takes hover; a modal dialog takes everything on every canvas of
   its window, with presses on its `::backdrop` targeting the `<dialog>`
   element and light-dismissing `closedby="any"` when outside the dialog's
   own box. Escape routes once, to the top surface, in order: an active
   IME composition on a focused text field, then a dismissable dialog or
   popover, then a focused text field cancel.
6. A shortcut publishes the same command as activating its element. A
   chord naming a modifier or key no device reports matches nothing.
7. A drop target accepts only the kinds its `acacia-drop` lists, split on
   ASCII whitespace as HTML splits a set of space-separated tokens.
8. A clipboard read is a request answered on a later frame; a window
   losing focus stops composing and drops a pending paste, and its
   pointers stay held until release or cancel.
9. Scroll offsets are asked of `acacia-ui-mount`'s scroll module; this
   crate has no scroll policy of its own.
10. The on-screen keyboard opens only when a controller activates an
    editable field and no native touch keyboard is active. Its layouts
    are compiled at build time by `build.rs` through
    `acacia-ui-compiler`.
11. A native select picker is one `WindowMenus` context request, anchored
    at the select's bottom-left in logical window units, with one item
    per eligible option keyed by its selection key. Its answer is taken
    by id in `EarlyUpdate`, before scripts drain a window's other
    context results: a choice selects the option and publishes `change`,
    and a dismissal only clears the select's active option.
12. Shift-range selection rules live in `src/collection.rs`; the anchor
    lives on `MountedUiInstance` (`selection_anchor`). Input passes walk
    and mutate mounted nodes through `LiveNode`, whose interaction
    pseudo-state writes notify relational selector readers.
13. Events keep the browser's order: hover leaves innermost-first and
    enters outermost-first; `dblclick` takes the platform's click limits;
    `wheel` precedes scrolling; `contextmenu` follows the release of a
    press within the drag slop; `dragenter` precedes `dragleave`; an edit
    fires `input` and its commit `change`, before `blur` or `submit`.
14. A cancelable event's default (DOM §2.10) waits only while an element on its path names the event in
    `acacia-on` or `acacia-on-capture`, the one way to register a listener; it runs in that frame's
    `LateUpdate`, after the cancels scripts wrote. A hop to a further listened cancelable event waits one
    more frame; a hop nothing listens to runs at once. A canceled click puts back the checkedness its
    checkbox or radio took as it was dispatched (HTML §4.10.5.5, legacy-canceled-activation). A `keydown`'s
    default holds the text its key types and the edits it makes, never what an IME composition commits;
    an invoke from assistive technology is a click, as a key's activation is.

## Dependencies

- `acacia-ui-mount` (mounted state, focus, scroll, hit test), `acacia-ui-api` (the input port), `acacia-ui-core`,
  `acacia-ui-style`, `acacia-ui-layout`, `acacia-ui-text`, `acacia-ui-controls`, `acacia-ui-paint`; `acacia-app`,
  `acacia-ecs`, `acacia-events`, `acacia-window`, `acacia-image`, `acacia-loader`, `acacia-core`; `acacia-ui-compiler` at build time.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-ui`; `acacia-tween` (`test-fixtures`) and
  `acacia-acceptance` optionally; `acacia-input-editor` and
  `acacia-test-host` in tests.

## Features

- `test-support`: exposes `test_support` (fixtures per interaction) with `acacia-input` action maps and
  `acacia-ui-mount/test-support`; turned on by the `acacia-ui` dev-dependency and `acacia-tween`'s `test-fixtures`.

## Testing

- `src/tests/lib/`: one file per interaction (pointer capture, hover,
  focus scopes, key order and repeat, text input, IME, clipboard,
  scrolling, popups, drag, shortcuts, on-screen keyboard, canceled defaults and more);
  `mounted_wheel.rs` mounts a canvas at a host element without paint;
  `select_keys.rs` and `split_drag.rs` drive a select and a splitter.
- Routing is tested here, not only through `acacia-ui`, so the crate's
  mutation sample is caught by its own tests: `breadth.acacia-ui-input`.

## Entry points

- `ui_input_system` and `ui_accessibility_action_system` in the `EarlyUpdate` UI input set, and
  `ui_default_action_system` and `publish_ui_context_claims` in `LateUpdate`, scheduled by `crates/acacia-ui/src/plugin.rs`.
