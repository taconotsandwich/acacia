# acacia-ui-input

Routes each window's input frame through the UI canvases mounted on it:
hover, pointer capture, focus, keys, text editing, scrolling, popups,
drags and shortcuts, ending in semantic actions and mounted state.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Reads `UiInputWindowFrame`s from `UiInputPort` and routes their
  ordered pointer and key steps across a window's canvases, mounted
  canvases included. Hover crossings emit non-bubbling `pointerleave`
  innermost-first and `pointerenter` outermost-first over the
  LCA-trimmed `hovered_chain`.
- Binds each pressed pointer to the element it pressed, and decides
  what a press, release, drag, wheel or pan means there. Every second
  click of a streak within the platform's double-click limits reports
  `dblclick` at the deepest element both clicks landed in. `wheel`
  reaches the element under the pointer, web-signed and in the
  report's own unit, before any box scrolls. `contextmenu` reaches the
  element the secondary button asked about, as it goes down or comes
  up by the platform's convention (and a Control-click on macOS, which
  clicks nothing), or the focused element for the ContextMenu key and
  Shift+F10; an authored `acacia-contextmenu` opens after it.
- Drives native controls, text fields (keys, selection, IME claims,
  clipboard), selects, trees, tables, tabs and split views. Live user
  edits emit `input`, while commits (blur before `blur`/`focusout`, Enter
  before `submit`, range/split release, immediate select/checkbox/radio
  commits) emit `change`. A select with `appearance: auto` and no
  `multiple` opens the OS picker through `WindowMenus` where menus are
  native, and its authored picker elsewhere.
- Publishes semantic actions and reports focus, text input, modal state
  and cursor requests back onto the port as `UiWindowReport`s.
- Carries out platform accessibility requests through the same
  reducers a pointer and keyboard use.
- Opens the in-engine on-screen keyboard for controller text entry.

## Layout

| Module | Responsibility |
|---|---|
| `src/system.rs` | `ui_input_system`, `publish_ui_context_claims` |
| `src/routing.rs`, `src/dispatch.rs` | one window's ordered steps across its canvases |
| `src/mounting.rs`, `src/hit_test.rs` | pointer positions per canvas, click targets |
| `src/capture.rs` | `UiPointerCapture`: the element each pressed pointer belongs to |
| `src/reduce.rs`, `src/publish.rs` | the shared state changes (`::slider-thumb` hover/active part states) and published actions; button/`command`/`commandfor` activation resolves through the nearest activatable ancestor while `click` targets the clicked child and bubbles |
| `src/navigate.rs`, `src/shortcut.rs` | focus movement from keys, `aria-keyshortcuts` chords |
| `src/field_input.rs`, `src/text_edit.rs`, `src/clipboard.rs` | text field keys, IME claims, copy, cut and paste |
| `src/select.rs`, `src/collection.rs`, `src/tree.rs`, `src/panels.rs`, `src/split.rs` | selects, collections, trees, tabs, split views |
| `src/scrolling.rs`, `src/drag.rs` | wheel, pan, scrollbar and key scrolling; drag and drop |
| `src/popup.rs` | which popup owns the pointer and what closes one; the hint shown after resting on an `interestfor` invoker or an element with `title`; the authored context menu raised after `contextmenu` |
| `src/window.rs`, `src/cancel.rs` | cursor requests; what a window losing focus lets go of |
| `src/platform.rs` | `ui_accessibility_action_system` |
| `src/osk.rs`, `build.rs` | `UiOnScreenKeyboard` and its compiled layouts |

## Key types

- `ui_input_system`: the one routing pass per frame.
- `UiPointerCapture`: pointer to element bindings while pressed.
- `UiOnScreenKeyboard`: the open on-screen keyboard per window.

## Flow

1. `ui_accessibility_action_system` applies what a platform client
   asked while the previous frame was shown.
2. `ui_input_system` releases stale captures, settles focus, applies
   the answers of native select pickers, takes the port's frames and
   queued `pending_text_edits`, routes each window in the order
   `acacia-ui-mount` gives and applies any pending text-edit commands to
   the focused field, then writes the window reports back.
3. `publish_ui_context_claims` refreshes context claims in
   `LateUpdate`, after scripts, popups and layout changed focus.

## Invariants and decisions

1. Input arrives only through `UiInputPort`; the crate reads no device
   and links `acacia-input` only under `test-support`.
2. The UI never writes window cursor commands. It claims cursor
   ownership in its report, and `cursor: auto` over anything but a
   splitter leaves the cursor to lower-priority contexts.
3. Capture is per pointer, not per canvas: what a pressed pointer
   reports goes to the element it pressed until it lifts.
   A press the platform cancels, one left outside a window that lost
   focus, and one a pan or pinch takes over end in `pointercancel`
   instead: no `pointerup`, click, drop or slider or split `change`
   follows, and the pointer stays its canvas's until it lifts.
4. A pointer, a key and an accessibility client end in the same
   reducers (including text selection and replacing selected text), so
   a client cannot change what an ordinary interaction cannot. Platform
   accessibility node ids and text run positions resolve through
   `acacia-ui-mount`'s opaque table to full `UiElementId` handles, so
   recycled rows resolve by their own generation; retired ids, inert
   nodes and a modal popup's background take no request.
5. The modal rule is read in one place: a menu takes the press that
   closes it and never takes hover; a modal dialog takes everything on
   every canvas of its window, with presses on its `::backdrop` targeting
   the `<dialog>` element and light-dismissing `closedby="any"` when
   outside the dialog's own box. Escape routes once, to the top surface,
   in order: an active IME composition on a focused text field, then a
   dismissable dialog or popover, then a focused text field cancel.
6. A shortcut publishes the same command as activating its element. A
   chord naming a modifier or key no device reports matches nothing.
7. A drop target accepts only the kinds its `acacia-drop` lists, split on
   ASCII whitespace as HTML splits a set of space-separated tokens. A
   drag reports `drag` at its source, then `dragenter` at the target it
   reaches before `dragleave` at the one it left, then `dragover` at the
   target it is held over as it arrives and as it moves there.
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
12. Collection shift-range selection rules live in `src/collection.rs`,
    while the selection anchor is stored on `MountedUiInstance`
    (`selection_anchor` and `set_selection_anchor`). Input passes walk
    and mutate mounted nodes through `LiveNode`. Interaction pseudo-state
    writes notify relational selector readers through the same handle.

## Dependencies

- `acacia-ui-mount` (mounted state, focus, scroll, hit test),
  `acacia-ui-api` (the input port), `acacia-ui-core`, `acacia-ui-style`,
  `acacia-ui-layout`, `acacia-ui-text`, `acacia-ui-controls`,
  `acacia-ui-paint`; `acacia-app`, `acacia-ecs`, `acacia-events`,
  `acacia-window`, `acacia-image`, `acacia-loader`, `acacia-core`;
  `acacia-ui-compiler` at build time.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-ui`; `acacia-tween` (`test-fixtures`) and
  `acacia-acceptance` optionally; `acacia-input-editor` and
  `acacia-test-host` in tests.

## Features

- `test-support`: exposes `test_support` (fixtures per interaction)
  with `acacia-input` action maps and `acacia-ui-mount/test-support`;
  turned on by the `acacia-ui` dev-dependency and `acacia-tween`'s
  `test-fixtures`.

## Testing

- `src/tests/lib/`: one file per interaction (pointer capture, hover,
  focus scopes, key order and repeat, text input, IME, clipboard,
  scrolling, popups, drag, shortcuts, on-screen keyboard and more).
  `mounted_wheel.rs` builds a canvas mounted at a host element from
  `UICanvas` and `UICanvasMount` components, without paint;
  `select_keys.rs` and `split_drag.rs` drive a closed select and a split
  view's separator.
- What this crate routes is tested here and not only through `acacia-ui`,
  so the crate's mutation sample is caught by its own tests.
- Step: `breadth.acacia-ui-input`.

## Entry points

- `ui_input_system` and `ui_accessibility_action_system` in the
  `EarlyUpdate` UI input set, and `publish_ui_context_claims` in
  `LateUpdate`, scheduled by `crates/acacia-ui/src/plugin.rs`.
