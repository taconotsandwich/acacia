# acacia-ui-api

The language-neutral UI contract: identities, values, actions,
control commands, bindings, snapshots and wire payloads that cross every
UI language boundary, with their checked byte layout and codecs.

Package: none. Zone: runtime.

## Responsibilities

- Declares every record C#, direct Rust and Rust scripts exchange with
  the running UI, as `#[repr(C)]` layouts with validating codecs.
- Frames those records into `UIMessage`s: a header, one root record and
  one byte arena for strings and lists.
- Publishes the ABI manifest (`abi/manifest.txt`) generated from the
  declarations themselves.
- Holds the authoring inventory types and `merge_authoring_fragments`.
- Defines the UI motion port other systems fill without linking the
  UI (`UIMotionPort`, `UIPropertyPort`, `UIPropertyBackend` for CSS
  transitions, `@keyframes`, and scroll motion), plus its schedule set
  names.
- Owns no renderer, platform backend or document model.

## Layout

| Module | Responsibility |
|---|---|
| `src/abi.rs`, `src/abi/` | `AbiDecodeError`, `AbiRecord`, `AbiType`, scalar and compound codecs, record macros |
| `src/arena.rs`, `src/message.rs`, `src/message/` | `UISliceRef`, `UIStringRef`, `UIMessage`, `UIMessageWriter`, limits |
| `src/manifest.rs`, `src/manifest/` | the checked manifest text and its type registry |
| `src/ids.rs`, `src/property.rs` | event-visible and control `UIPropertyId`s and stable UI identifiers (elements cross the wire as `u64` ECS entity bits, zero when absent) |
| `src/value.rs`, `src/option.rs` | `UIValue`, collection keys, named option records |
| `src/style.rs`, `src/style/` | shared wire value types and geometry/paint primitives used by controls, draw lists and CSS |
| `src/action.rs`, `src/action/`, `src/input.rs` | internal wire event record (`UIEventRecord`), `UI_EVENT_TABLE`, `UI_EVENT_NAMES`, `dom_event_name`, `UIEventSet`, pointer facts |
| `src/web_event.rs` | script-facing DOM `UIEvent` and typed web event structs (`PointerEvent`, `KeyboardEvent`, `FocusEvent`, `InputEvent`, `WheelEvent`, `DragEvent`, `ToggleEvent`, `CommandEvent`) |
| `src/command.rs`, `src/command/` | control-property, class, state, binding, collection, query and draw commands and their results |
| `src/binding.rs`, `src/snapshot.rs`, `src/geometry.rs` | bindings, collections, snapshots, rects and hit tests |
| `src/presentation.rs` | owned Rust-side presentation records |
| `src/navigation.rs` | focus, scrolling, selection and popup vocabulary |
| `src/authoring.rs`, `src/authoring/` | fragments, entries, manifest merge and digest |
| `src/listener.rs` | listener options, owners and the callback a listener slot owns |
| `src/motion.rs` | motion port, scroll motion tracks (`UIScrollMotion`, `UIScrollAxisCurve`), property backend traits, schedule set names |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `UIMessage` / `UIMessageWriter`: one wire message and its builder.
- `UIEvent` and the 8 typed web events (`PointerEvent`, `KeyboardEvent`,
  `FocusEvent`, `InputEvent`, `WheelEvent`, `DragEvent`, `ToggleEvent`,
  `CommandEvent`): decoded from internal wire `UIEventRecord`s keyed by DOM
  event name via `UI_EVENT_NAMES`. Wheel events preserve pointer facts and
  delta unit.
- `UIPresentationCommand` and `UICommandResult`: control, class, state,
  binding, collection and query operations and their answers.
  `AddEventListener` names a DOM event string (`event_type`) and a
  `callback` value the registering side resolves (a GC handle for managed
  code) and answers with the engine-minted `UIListenerId` in
  `UICommandResultValueData::Listener`; `RemoveEventListener` names the
  element and that id.
- `UIListenerCallback` (feature `ecs`): the callable a listener slot
  owns, called with a `UIListenerCall` and the running
  `UIDispatchOutcome`. It reports its owner as a `UIListenerHostKind`
  (Rust, managed or engine) and, for a Rust script, the instance, so a
  host can sweep its own listeners. No record carries the kind; it
  stays in the manifest, which never withdraws a variant.
- `UIValue`, `UIPropertyValue`: runtime binding/collection values and
  wire control-property payloads.
- `UIAuthoringFragment`, `UIAuthoringManifest`, `UIAuthoringEntryId`:
  the authoring inventory and its merge result.

## Invariants and decisions

1. Every ABI record has explicit integer widths, no pointers, no Rust
   enum layout and no platform-sized integers. Optionality is a named
   record, a union is a discriminant beside a fixed payload, and a list
   or string is an offset into the message arena.
2. Decoding rejects unknown discriminants, bad ranges, non-finite
   numbers, invalid UTF-8, non-zero reserved bytes and payload-kind
   mismatches before a caller sees the record.
3. The manifest reads sizes and offsets back from the compiler, and a
   unit test fails when `abi/manifest.txt` differs from the
   declarations, so no layout changes without showing in review.
4. Identifiers are opaque numbers of fixed width; no surface derives
   meaning from their order.
5. `merge_authoring_fragments` is independent of fragment order and
   refuses duplicate keys, id collisions, owner mismatches, schema
   version conflicts, missing coverage owners and duplicate surfaces.
6. Geometry results are logical window units; no record carries a
   physical pixel or a device scale factor.

## Dependencies

- `acacia-api-desc`, `acacia-core`, `acacia-curve`, `acacia-events`,
  `acacia-value`, optional `acacia-ecs`; `glam`, `serde`, `thiserror`,
  `uuid`.
- Its direct and transitive dependencies are limited to shared
  descriptor crates (`ui_api_depends_only_on_shared_descriptors` in
  `dependency_contract`).
- Dependents: every UI crate but `acacia-ui-layout`,
  `acacia-ui-controls` and `acacia-ui-import` (`acacia-ui-shader-aot`
  only in tests); also `acacia-runtime`, `acacia-tween`, `acacia-bindgen`,
  `acacia-editor-host`, `acacia-editor-app`, `acacia-editor-rs`,
  `acacia-test-host`, `acacia-vfx`, `acacia-video` and several editor crates.

## Features

- `ecs`: makes the port holders ECS resources and adds the
  world-facing port traits (`UIPropertyBackend`, `UIMotionHost`).
  Turned on by `acacia-ui-mount`, `acacia-runtime` and the `ui` feature
  of `acacia-tween`.

## Testing

- `src/tests/<module>/`: codec round trips and refusals per record
  family, message and command-batch limits, the event table, authoring
  merge, motion values, property access, and `src/tests/manifest/` for
  the committed manifest.
- Steps: `breadth.acacia-ui-api`, `quality.dependency-contract`, and
  `fast.bindgen-consistency` for the generated bindings.

## Entry points

- `script`: opt-in script surface re-exporting UI values, ids, DOM `UIEvent` + 8 typed web events, bindings and input types.
