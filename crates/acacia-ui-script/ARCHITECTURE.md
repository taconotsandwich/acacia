# acacia-ui-script

The presentation surface a Rust script reads and writes: a command queue,
a published snapshot and an action event stream over mounted UI
documents, plus a proxy that offers the same surface on a thread that
holds no UI world.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Owns the three things a script declares access to:
  `UIPresentationCommands` (a resource it writes), `UIPresentationSnapshot`
  (a resource it reads) and `UIActionEvent` (an ECS event), and the three
  systems that move them through the frame.
- Routes each canonical `UIPresentationCommand` of `acacia-ui-api` to the
  mounted instance that owns its target and calls the presentation
  functions of `acacia-ui-mount`; it decides no facet's meaning itself.
- Runs canonical command batches directly
  (`execute_presentation_message`) and applies batches recorded on
  another thread (`apply_presentation_messages`).
- Never hands a script a document, node, style or layout box.

## Layout

| Module | Responsibility |
|---|---|
| `commands` | `UIPresentationCommands`: typed builders over the canonical records, declared element access, a frame request |
| `apply`, `query`, `collection`, `collection_focus`, `text_selection`, `tree`, `draw`, `property` | One frame's commands applied in order, each answered with a `UICommandResult`; `property` serves control-property reads, writes and clears by state-property row; an input that picks its value (a color or date-like input) reads and takes it as a string, a file input reads its value as HTML does, takes only the empty string and lists its `files` as path keys, and `value-as-number` reads as no value and clears to empty where HTML reads and writes NaN |
| `value`, `arena` | Wire values to mounted values and back; `UIMessageArena`, `arena_str`, `arena_slice` |
| `project`, `snapshot` | Projecting declared elements via `LiveNode` into `UIDocumentSnapshot`s; `UIPresentationSnapshot`; `UIScriptCommandResults` between passes |
| `action` | `UIActionEvent` with its own arena; `UIScriptActionCursor` |
| `event` | `UIEvent` wraps the decoded delivery and updates its dispatch outcome |
| `systems` | `ui_script_action_publish_system`, `ui_script_command_system`, `ui_script_snapshot_system` |
| `direct` | `execute_presentation_message`, `apply_presentation_messages`, `canvas_owns_element`, `canvas_owns_listener`, `remove_listeners_of` |
| `proxy` | `UIPresentationProxy`, `UIPresentationProxyBinding`, `UIProxyError`; `src/proxy/forward.rs` holds `UIPresentationForwarder` and `UIPresentationForward` |
| `rows` | `UICollectionRows`, `UICollectionRow`: publish keyed rows only when they changed |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `UIPresentationCommands`: the queue. Each builder returns the
  `UICommandId` the next snapshot answers; text keys and values are
  interned in its arena. `declare_access` chooses which elements the
  snapshot carries, kept in slot order.
- `UIPresentationSnapshot`: one frame's documents (identity, mount
  generation, focus, declared element records) and the results of the
  commands it retired, read through accessors over its arena.
- `UIActionEvent`: the canonical `acacia-ui-api` action record wrapped as
  an `Event`, with the producing canvas and a copy of every byte its
  payload names. Scripts can read the dispatch phase, the property
  edited by input and change actions, and whether the action is
  cancelable. Authored event attributes deliver passive records. A synchronous `UIEvent` controls the default during dispatch.
- `UIPresentationProxy`: thread-confined; answers what it can without the
  world and records writes for the owning thread.

## Flow

1. `EarlyUpdate`: `ui_script_action_publish_system` copies the actions
   past `UIScriptActionCursor` out of the engine event queue and swaps
   the `UIActionEvent` queue, so scripts see this frame's actions.
2. Scripts write commands during `Update`.
3. `LateUpdate`, before style: `ui_script_command_system` forwards a
   frame request to `FrameDemand`, takes the queue, applies every command
   except geometry reads (a `RECT` get, a window hit test), which wait,
   and holds the results in `UIScriptCommandResults`.
4. `LateUpdate`, after layout, semantics and cursor:
   `ui_script_snapshot_system` answers the held reads in their written
   positions, projects the declared elements and publishes the snapshot,
   then asks for another frame when it or the action stream holds news.
5. Across threads: the owning world keeps a `UIPresentationForwarder`
   and sends a `UIPresentationForward` each frame, which the proxy takes
   with `receive`. The proxy's thread hands back the batches it recorded
   (`take_recorded`), and the owner applies them with
   `apply_presentation_messages` before its next layout.

## Invariants and decisions

1. Every command with a readable identity gets exactly one result, in
   written order; a command naming nothing mounted is refused, never
   dropped.
2. Commands apply before style, layout and paint, so a write shows in
   the same frame; geometry reads are answered after layout, so they
   report the box this frame lays out.
3. Publishing replaces the whole snapshot, so a reader never sees half
   of two frames. A frame that retired no command and changed no mount
   keeps its documents instead of projecting them again.
4. A `UIActionEvent` owns copies of its bytes, because the stream's
   retention is bounded. The cursor reports an overrun and restarts at
   the oldest retained action rather than dropping actions silently.
5. The proxy refuses a whole batch that reads live presentation
   (`UIProxyError::NeedsWorld`) instead of guessing; a write the owner
   later refuses is logged where it is decided.
6. A window command meets the window's canvases in the order
   `acacia-ui-mount`'s `routing_order` gives, topmost first and a mounted
   canvas just ahead of its host: focus clears and moves, and a hit test
   lands, on the canvas a click there would reach.
7. Listener registration requires a world and is refused by the proxy.
   `execute_presentation_message` takes the caller's resolver, which turns
   an `AddEventListener`'s `callback` value into the `UIListenerCallback`
   the listener slot owns. It is asked only once the element and event are
   known to take the listener, so whatever it resolves belongs to the slot;
   `apply_presentation_messages` and the frame's command pass resolve
   nothing, and refuse the listener. The id the slot answers to comes back
   in `UICommandResultValueData::Listener`. This crate owns no callables:
   `acacia-script-host` and `acacia-ui-ffi` make them. The script host's
   teardown calls `remove_listeners_of` to drop a Rust script instance's,
   and managed play's administrative reset in `acacia-runtime` calls it to
   drop every managed one.
8. The crate forbids `unsafe` code.

## Dependencies

- `acacia-ui-mount` (document store, presentation functions, action
  records), `acacia-ui-api` (presentation values), `acacia-ui-style`,
  `acacia-ecs`, `acacia-app`, `acacia-events`, `acacia-value`,
  `acacia-window`, `acacia-core`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-ui` (registers the systems and resources),
  `acacia-ui-ffi` (direct execution and the bound proxy),
  `acacia-editor-app`, `acacia-editor-ui`, `acacia-launcher-ui`, the
  editor shells of `acacia-graph-editor`, `acacia-timeline-editor` and
  `acacia-animation3d-editor`, `acacia-ui-editor` and `acacia-runtime`.

## Features

- `test-support`: exposes `test_support`, canonical batch and pointer
  helpers; `acacia-ui` turns it on for its tests.

## Testing

- `src/tests/` drives the surface by hand, without input or paint:
  `world.rs` mounts canvases and runs the script passes between the
  mount crate's style, layout and semantics passes. The queue and the
  arena (`queue.rs`, `arena.rs`), the command and snapshot passes
  (`commands.rs`, `snapshot.rs`), the action stream (`actions.rs`),
  direct execution (`direct.rs`) and the proxy (`proxy.rs`) each have a
  file. Tests that run a whole frame, input and paint included, live in
  `crates/acacia-ui/src/tests/lib/frame/script/`.
- Steps: `breadth.acacia-ui-script`; `breadth.acacia-ui` runs the frame
  tests; `breadth.acacia-ui-ffi` runs cross-thread presentation through
  the proxy.

## Entry points

- The three systems, which `acacia-ui`'s plugin schedules in
  `UI_EARLY_INPUT_SET`, `UI_PRE_STYLE_SET` and `UI_POST_CURSOR_SET`.
- `execute_presentation_message`, `apply_presentation_messages`,
  `remove_listeners_of` and `UIPresentationProxy::bind`.
- `script`: opt-in script surface re-exporting `UIEvent`.
