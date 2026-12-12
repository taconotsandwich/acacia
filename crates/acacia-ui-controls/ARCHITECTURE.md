# acacia-ui-controls

Headless widget math: the pure reducers behind sliders, number fields,
text fields, radios, progress bars, trees, dock tabs, previews and time
spans, shared by the runtime UI and the editor's script UI so both map
pointers, edits and values through one implementation.

Package: none. Zone: runtime.

## Responsibilities

- Owns the value math of range controls (`slider`, `range`, `scrub`,
  `format`), the gesture and edit state machines (`field`, `value_edit`,
  `pointer`, `choice`, `follow_scroll`, `preview`) and small layout
  helpers (`tree`, `ruler`, `time_span`, `progress`, `radio`).
- Holds no element, world, text or drawing type: every function takes
  plain numbers, strings and the state it reduces, and returns what
  changed. The caller applies the effect.
- Has no dependency of any kind, optional or target-specific
  (`ui_controls_has_no_runtime_dependencies` in `dependency_contract`).

## Layout

| Module | Responsibility |
|---|---|
| `slider`, `range`, `scrub` | `value_at_fraction`, `fraction_of_value`, `fraction_from_pointer`, `value_from_pointer`, `snap_step`, `parse_step`, `step_value` over `StepOp`; `normalize`; `linear_value` for timeline scrubbing |
| `format` | `parse_value`, `format_canonical`, `format_display` |
| `field` | `FieldEdit`: a text edit's dirty state and commit lifecycle over `FieldEvent`, returning `FieldEffect` |
| `value_edit` | `ValueEdit`: drag preview, inline input and keyboard steps of a numeric value, returning `ValueEffect` |
| `pointer` | `PointerGesture`: press, drag threshold, click, drop and cancel under a `Policy` (`TREE`, `DOCK`) |
| `choice` | `ChoiceSession`: a picker's captured target while its popup is open |
| `follow_scroll` | `FollowScroll`: keeps a growing list pinned to its bottom until the user scrolls away |
| `preview` | `Preview`: image zoom, pan and picking a normalized point in the fitted image |
| `progress`, `radio` | `progress_display` (`ProgressDisplay`); `radio::press` and `radio::selected` over `RadioMember` |
| `tree`, `ruler`, `time_span` | `tree_drop_target` (`TreeDropTarget`, `TreeDropZone`); `ruler_ticks`; `drag_time_span` (`TimeSpan`, `TimeSpanDrag`) |

## Key types

- `FieldEdit`, `ValueEdit`, `PointerGesture`, `ChoiceSession`,
  `FollowScroll`, `Preview`: caller-owned state with one `transition`
  method each. The caller passes the event and the element's current
  facts (bound text, range, target) and gets back an effect to apply.
- `StepOp`: the keyboard step vocabulary that `acacia-ui-mount` and
  `acacia-ui-input` share for range controls, scrolling and split
  handles.

## Invariants and decisions

1. `format_canonical` is plain `Display` formatting of an `f32`. The
   runtime compares attribute strings to detect change, so its output
   must stay byte-identical.
2. Range math runs in `f64` and clamps into the normalized range. A
   `max` below `min` collapses to `min` (`normalize`); a span of zero
   yields fraction `0.0` and value `min`. `snap_step`,
   `value_from_pointer` and `step_value` never return `-0.0`.
   A stepped value follows HTML's step mismatch rule: the nearest
   `min + k * step` not past `max`, the larger of two equally near.
   `parse_step` reads `any` as no step and anything else invalid as the
   default step its caller names.
3. `FieldEdit`, `ValueEdit`, `ChoiceSession` and `PointerGesture`
   record the target they captured. An event for another target
   cancels, resets the edit to the bound value or is ignored, so a
   rebuilt or reused element never commits a stale edit.
4. `drag_time_span` always applies the delta to the original span, so
   repeated pointer updates do not accumulate rounding error; trimming
   the start keeps the end fixed.
5. A radio turns on and never off by itself: a disabled or already
   checked member leaves the group unchanged, and of several checked
   members the last one counts.
6. The crate forbids `unsafe` code.

## Dependencies

- None, not even dev-dependencies.
- Dependents: `acacia-ui-mount` (control values, radios, progress,
  semantics), `acacia-ui-input` (`StepOp` for splits and scrolling),
  `acacia-editor-ui` (the editor's script UI), `acacia-editor`,
  `acacia-graph-editor`, `acacia-timeline-editor`,
  `acacia-animation3d-editor`.

## Testing

- Unit tests in `src/tests/`, one file or folder per module.
- Steps: `breadth.acacia-ui-controls`; `quality.dependency-contract`
  runs `ui_controls_has_no_runtime_dependencies`.

## Entry points

None.
