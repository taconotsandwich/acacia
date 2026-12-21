# acacia-ui-script

The presentation surface a Rust script reads and writes: a command queue and
published snapshot over mounted UI documents, plus a proxy that presents and
forwards DOM UI events to a thread holding no UI world.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Owns `UIPresentationCommands` (written by scripts), `UIPresentationSnapshot`
  (read by scripts), and the two passes that apply commands and publish the
  snapshot each frame.
- Routes each canonical `UIPresentationCommand` of `acacia-ui-api` to the
  mounted instance that owns its target and calls `acacia-ui-mount`; decides no
  facet's meaning itself.
- Executes canonical command batches directly (`execute_presentation_message`)
  and applies off-thread recorded batches (`apply_presentation_messages`).
- Re-exports `UIEvent` and the 8 typed DOM web event structs from
  `acacia-ui-api`.
- Never hands a script a document, node, style or layout box; no `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `commands` | `UIPresentationCommands`: typed builders over canonical records, declared element access, frame request |
| `apply`, `query`, `collection`, `collection_focus`, `text_selection`, `tree`, `draw`, `property` | Applies one frame's commands in order, answering each with a `UICommandResult`; validates DOM string `event_type` on `AddEventListener` |
| `value`, `arena` | Wire values to mounted values and back; `UIMessageArena`, `arena_str`, `arena_slice` |
| `project`, `snapshot` | Projects declared elements into `UIDocumentSnapshot` (including root `UIElementId`); `UIPresentationSnapshot`; `UIScriptCommandResults` |
| `systems` | `ui_script_command_system`, `ui_script_snapshot_system` |
| `direct` | `execute_presentation_message`, `apply_presentation_messages`, `add_canvas_event_listener`, `remove_canvas_event_listener`, `canvas_owns_element`, `canvas_owns_listener`, `remove_listeners_of` |
| `proxy` | `UIPresentationProxy`, `UIPresentationProxyBinding`, `UIProxyError`; `src/proxy/forward.rs` holds `UIPresentationForwarder`, `UIPresentationForward`, `ForwardedUIEvent` |
| `rows` | `UICollectionRows`, `UICollectionRow`: publish keyed rows only when changed |

## Key types

- `UIPresentationCommands`: the command queue. Each builder returns the
  `UICommandId` answered in the next snapshot.
- `UIPresentationSnapshot`: one frame's mounted documents (`canvas`,
  `document_instance`, `generation`, `root`, `focused`, declared element
  records) and retired command results.
- `UIPresentationProxy`: thread-confined proxy; answers lookups locally,
  records writes for the owning thread, and buffers forwarded `ForwardedUIEvent`
  records per canvas (`take_events` / `take_event_wire`).

## Flow

1. Scripts write commands during `Update` and register DOM event listeners
   through `acacia-script-host` or `acacia-ui-ffi`.
2. `LateUpdate`, before style: `ui_script_command_system` forwards any frame
   request to `FrameDemand`, applies non-geometry commands, and holds layout
   reads in `UIScriptCommandResults`.
3. `LateUpdate`, after layout, semantics and cursor: `ui_script_snapshot_system`
   answers held geometry reads, projects declared elements, publishes the
   snapshot, and requests another frame when snapshot news arrived.
4. Across threads: the owning world's `UIPresentationForwarder` sends a
   `UIPresentationForward` (canvas descriptors + wire UI events from
   `EngineEventQueue`) to the proxy (`receive`); the proxy records write batches
   (`take_recorded`) and yields per-canvas events (`take_events` /
   `take_event_wire`).

## Invariants and decisions

1. Every command with a readable identity gets exactly one result in written
   order; commands naming unmounted targets are refused.
2. Commands apply before style, layout and paint; geometry reads are answered
   after layout.
3. Publishing replaces the whole snapshot. A frame retiring no command and
   changing no mount keeps its existing projected documents.
4. The proxy refuses a whole batch that reads live presentation
   (`UIProxyError::NeedsWorld`) instead of guessing.
5. Window commands visit canvases in `acacia-ui-mount`'s `routing_order`.
6. Listener registration requires a world and is refused by the proxy.
   `AddEventListener` carries a DOM event name string validated against
   `acacia_ui_api::is_dom_event_name`. `execute_presentation_message` resolves
   the callback only after target and event validation; teardown drops
   listeners via `remove_listeners_of`.

## Dependencies

- `acacia-ui-mount`, `acacia-ui-api`, `acacia-ui-style`, `acacia-ecs`,
  `acacia-app`, `acacia-events`, `acacia-value`, `acacia-window`, `acacia-core`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app`.
- Dependents: `acacia-ui`, `acacia-ui-ffi`, `acacia-script-host`,
  `acacia-editor-host`, `acacia-editor-app`, `acacia-editor-ui`,
  `acacia-launcher-ui`, domain editor crates and `acacia-runtime`.

## Features

- `test-support`: exposes canonical batch and pointer test helpers.

## Testing

- `src/tests/` drives `world.rs`, `queue.rs`, `arena.rs`, `commands.rs`,
  `snapshot.rs`, `direct.rs`, and `proxy.rs` without input or paint.
- Full-frame script tests live in `crates/acacia-ui/src/tests/lib/frame/script/`.

## Entry points

- `ui_script_command_system`, `ui_script_snapshot_system`,
  `execute_presentation_message`, `apply_presentation_messages`,
  `remove_listeners_of`, `UIPresentationProxy::bind`.
