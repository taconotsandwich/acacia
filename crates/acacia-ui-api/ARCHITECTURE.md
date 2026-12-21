# acacia-ui-api

The language-neutral UI vocabulary: identities, values, DOM events, styling
primitives, authoring inventory, motion ports, and the compact validating
binary codecs shared across the Rust/C# UI boundary.

Package: none. Zone: runtime.

## Responsibilities

- Declares shared UI identifiers, enums, bitmasks, values, bindings,
  collections, navigation vocabulary, geometry records, and DOM event types.
- Encodes and decodes compact little-endian FFI payloads (`value_codec` and
  `event_codec`) shared with C# (`UIValueCodec` and `UIEventCodec`).
- Holds the authoring inventory types and `merge_authoring_fragments`.
- Defines the UI motion port other systems fill without linking the
  UI (`UIMotionPort`, `UIPropertyPort`, `UIPropertyBackend` for CSS
  transitions, `@keyframes`, and scroll motion), plus its schedule set
  names.
- Owns no renderer, platform backend or document model.

## Layout

| Module | Responsibility |
|---|---|
| `src/ids.rs`, `src/property.rs` | Event-visible and control `UIPropertyId`s, `UIStateProperty`, and fixed-width UI identifiers (elements cross FFI as `u64` ECS entity bits, zero when absent) |
| `src/value.rs` | `UIValue`, `UICollectionKey`, `UIBindingWrite`, `UICollectionRecord`, `UICollectionChange`, `UIDrawKind`, `UICommandError` |
| `src/value_codec.rs`, `src/event_codec.rs` | Compact little-endian codecs for values, collection keys/records/diffs, binding writes, text ranges, draw items, and 168-byte `FfiUIEvent` headers + trailing payloads |
| `src/style.rs`, `src/style/` | Shared geometry/paint primitives used by controls, draw lists and CSS (`UILengthPercentage`, `UIPosition2`, `UITextRange`, blend/fit/repeat/sampler enums) |
| `src/action.rs`, `src/action/`, `src/input.rs` | `UI_EVENT_TABLE`, `UI_EVENT_NAMES`, `dom_event_name`, `UIEventSet`, `UIActionPayload`, pointer facts and input enums |
| `src/web_event.rs` | Script-facing DOM `UIEvent` and 8 typed web event structs (`PointerEvent`, `KeyboardEvent`, `FocusEvent`, `InputEvent`, `WheelEvent`, `DragEvent`, `ToggleEvent`, `CommandEvent`) |
| `src/geometry.rs`, `src/navigation.rs` | `DomRect`, `UIElementRect`, `UIExtent`, `UIPresentationHit`; focus, scrolling, selection and popup vocabulary |
| `src/authoring.rs`, `src/authoring/` | Authoring fragments, entries, manifest merge and digest |
| `src/listener.rs`, `src/engine.rs` | Listener options, host kinds and `UIListenerCallback` (feature `ecs`); engine listener and event helpers (`ui_listener_callback`, `ui_listener_id`, `event_canvas`, `event_from_action`, `prepare_synthetic_event`, `UIActionEventInit`, `UISyntheticEventInit`) |
| `src/motion.rs` | Motion port, scroll motion tracks (`UIScrollMotion`, `UIScrollAxisCurve`), property backend traits, schedule set names |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `UIEvent` and the 8 typed web events (`PointerEvent`, `KeyboardEvent`,
  `FocusEvent`, `InputEvent`, `WheelEvent`, `DragEvent`, `ToggleEvent`,
  `CommandEvent`): keyed by DOM event name via `UI_EVENT_NAMES` and
  encoded for managed dispatch by `event_codec`.
- `UIListenerCallback` (feature `ecs`): the callable a listener slot owns,
  called with a `UIListenerCall` and the running `UIDispatchOutcome`. It
  reports its owner as a `UIListenerHostKind` (Rust, managed or engine) and,
  for a Rust script, the instance, so a host can sweep its own listeners.
- `UIValue`, `UIBindingWrite`, `UICollectionRecord`, `UICollectionChange`,
  `DomRect`: runtime values, bindings, collections and layout rects.
- `UIAuthoringFragment`, `UIAuthoringManifest`, `UIAuthoringEntryId`:
  the authoring inventory and its merge result.

## Invariants and decisions

1. Binary FFI codecs (`value_codec`, `event_codec`) use explicit fixed-width
   little-endian layouts and reject unknown discriminants, bad lengths,
   non-finite numbers, invalid UTF-8 and trailing garbage before callers
   observe a decoded record.
2. Identifiers are opaque numbers of fixed width; no surface derives
   meaning from their order.
3. `merge_authoring_fragments` is independent of fragment order and
   refuses duplicate keys, id collisions, owner mismatches, schema
   version conflicts, missing coverage owners and duplicate surfaces.
4. Geometry results (`DomRect`, `UIElementRect`) are logical window units;
   no record carries a physical pixel or a device scale factor.

## Dependencies

- `acacia-api-desc`, `acacia-core`, `acacia-curve`, `acacia-events`,
  `acacia-value`, optional `acacia-ecs`; `glam`, `serde`, `thiserror`,
  `uuid`.
- Its direct and transitive dependencies are limited to shared
  descriptor crates (`ui_api_depends_only_on_shared_descriptors` in
  `dependency_contract`).
- Dependents: every UI crate except `acacia-ui-layout`,
  `acacia-ui-controls` and `acacia-ui-import` (`acacia-ui-shader-aot`
  only in tests); also `acacia-runtime`, `acacia-tween`, `acacia-bindgen`,
  `acacia-editor-host`, `acacia-editor-app`, `acacia-editor-rs`,
  `acacia-test-host`, `acacia-vfx`, `acacia-video` and several editor crates.

## Features

- `ecs`: makes the port holders ECS resources and adds the
  world-facing port traits (`UIPropertyBackend`, `UIMotionHost`) and
  `UIListenerCallback`. Turned on by `acacia-ui-mount`, `acacia-runtime`,
  `acacia-editor-host` and the `ui` feature of `acacia-tween`.

## Testing

- `src/tests/<module>/`: binary codec round trips and refusals, the event
  table, authoring merge, motion values, and property access.
- Steps: `breadth.acacia-ui-api`, `quality.dependency-contract`, and
  `fast.bindgen-consistency` for the generated bindings.

## Entry points

- `script`: opt-in script surface re-exporting UI values, ids, `DomRect`,
  DOM `UIEvent` + 8 typed web events, bindings and input types.
