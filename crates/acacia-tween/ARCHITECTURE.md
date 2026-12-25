# acacia-tween

Tweening: immutable tween and sequence definitions and the one native
playback runtime that Rust code and C# scripts both drive.

Package: `acacia-tweening`. Zone: runtime.

## Responsibilities

- Owns the definition model (`TweenClip`, `TweenTarget`, `TweenSettings`),
  the `Tween` world resource that admits, advances, writes and retires
  playbacks and takes the starts and controls Rust scripts queue on it,
  callback delivery, editor preview and session reset.
- Writes transforms, registered component fields, named outputs and, by
  feature, audio, camera and renderer material overrides through adapters;
  drives UI CSS transitions and `@keyframes` through `runtime::ui_tracks`.
- Holds no C ABI and no managed code: `acacia-tween-ffi` exports the
  runtime to C#, and the editor surfaces live in `acacia-tweening-editor`.

## Layout

| Module | Responsibility |
|---|---|
| `clip`, `tween`, `sequence`, `settings`, `repeat`, `effects` | Definitions: `TweenClip` nodes (tween, delay, callback, sequence with placements), one-call starts (the `Tween` resource's script methods and the engine's `WorldTween`), the `TweenSequence` builder, ease or curve, repeat and cycle mode, clock, phase, conflict policy, shake and punch |
| `target`, `typed_binding`, `registry`, `bindings` | Destinations: `TweenTarget` over a `TargetBinding` (transform, field, component path, output, adapter, named, channel mask); `TweenBinding` and `TweenRegistry` for registered fields; `TweenBindings` resolve named targets and callbacks at play |
| `handle`, `id`, `lifecycle`, `completion`, `dispatch`, `error` | `TweenHandle` over a generational `TweenId`, `PlaybackLease`, waits and cancellation, `TweenOutcome`, the `TweenCompleted` and `TweenTerminated` events, `TweenDispatchReport` |
| `runtime` | `Tween`; `admission` (play), `direct` (a start checked before admission), `requests` (what scripts queue), `advancement` (domain steps), `ordering` (per clock and phase lists), `ownership` (conflict claims), `capture`, `sampling`, `writes`, `events` and `callbacks` (notifications), `control`, `preview`, `session` (reset), `one_shot`, `schedule` |
| `runtime::ui_tracks` | With `ui`: `TweenUIMotionHost`, which runs UI CSS transitions, `@keyframes`, and scroll motion tracks in `UITrackBank` |
| `adapters` | Audio voice volume and pitch, camera field of view and orthographic size, and one renderer entity's override of one material property (`MaterialOverrides`, keyed by `MaterialPropertyKey`), each behind its feature |
| `output` | Hidden: `OutputState` values a tween writes for a callback or a script to read; `output::registry` with `script-bridge` |
| `wire`, `serialization` | Hidden `wire` decoder shared with the C ABI (`wire::bindings` decodes the binding transport); the tween asset codec over versioned JSON, reached through `engine::clip_serialize` and `engine::clip_deserialize` |
| `arena`, `capacity`, `time`, `value_ops`, `measurement` | Preallocated generational `Arena` with slot reservation; `TweenCapacity`, `TweenStatistics` and the fallible pool reservations; cycle sampling; `acacia_value::Value` shape helpers; opt-in counters |
| `src/script.rs`, `src/engine.rs` | Opt-in script API re-exports; engine-internal `WorldTween`, `OneShotSequence`, `TweenTypeSeal` (each tweenable type's shape and `Value` conversion), world controls, the asset codec, and wire/binding helpers |

## Key types

- `TweenClip`: a shareable, reusable definition. It compiles once per node
  into a `PreparedClip` (kept in a `OnceLock`), which every play of the clip instantiates.
- `Tween`: the world resource holding every live playback in an `Arena<Playback>`,
  the per-domain order, pooled node storage, the write and notification queues,
  the capacity budgets and the request queue; the Rust twin of C#'s `Tween`,
  which a script reaches through `ScriptCtx::resource_mut`.
- `TweenHandle`: identity only. Queries read the live playback and report
  nothing once it retired; results come from a wait, an observer or the
  `TweenTerminated` event.
- `TweenPlugin`: installs the runtime with a `TweenCapacity` and the scheduled systems;
  also the entry for manual advance, snapshots, statistics and `TweenPlugin::reset`.

## Flow

1. Play: `runtime::admission::play` prepares the clip, compiles a `Playback`
   into pooled storage, checks open previews for conflicts and reserves the
   root against `TweenCapacity`; targets are claimed when a leaf activates.
   A script, holding the resource but not the world, reserves an arena slot,
   gets its handle and queues a `runtime::requests::Request`; every advance
   admits the queue in order first. A refused start frees its slot and logs a
   warning, and its handle reads as ended.
2. Advance: `runtime::schedule::install` adds an exclusive system to `EarlyUpdate`,
   `FixedUpdate`, `Update` and `LateUpdate`; each calls `runtime::advance` for the game,
   real and every custom clock. A fixed step is game time: the real and custom clocks take
   what acacia-app's `TimeState::fixed_step_secs` says the step is on them. `advancement` runs
   `maintain`, then `preflight`, then splits the delta at the next start, capture or end
   boundary and steps each piece.
3. Write: `stage_writes` samples every active leaf and writes in
   hierarchy depth order, then authored order; retirements become
   notifications and engine events.
4. Deliver: the `acacia_tween_callbacks` system in `EarlyUpdate` drains the queued
   callbacks through `runtime::dispatch`, after script time and the early advance.

## Invariants and decisions

1. Defining touches no world: building a clip or target reads no value
   and allocates no playback. Values are captured when a node activates.
2. Capacity is fixed at install. `Arena` provisions every slot up front, admission past a limit
   fails with `TweenError::CapacityExceeded`, and initializing again with other limits fails with
   `TweenError::InitializationMismatch`. Scripts pass the capacities, so each pool is reserved
   fallibly before it is filled: a refused size fails the install with `TweenError::Allocation`.
3. `preflight` refuses a whole domain step before any playhead moves when
   the notification or output budget would overflow; the next scheduled
   step retries from the same state.
4. User code never runs inside advancement. Callbacks queue and run in
   `dispatch`; each runs under `catch_unwind`, the rest of the batch still
   runs, and the scheduled system resumes the first panic afterwards.
   Reentrant work goes to a later dispatch.
5. `TweenConflictPolicy` on a root governs other roots (replace, reject or coexist on a
   shared target); inside one composition a later authored node takes write precedence.
6. Reset (`runtime::session`) restores previews, retires every playback and
   refuses any play meanwhile (`TweenError::SessionResetInProgress`); arena
   generations survive, so old handles stay stale.
7. `TweenPreview` is an exclusive editor session: each seek restores the original
   values and evaluates the clip at that time without advancing any playback;
   restoring writes the originals back to every surviving target.
8. Serialized clips hold symbolic targets and callbacks only; `engine::clip_deserialize`
   refuses concrete runtime descriptors. The codec is engine-only: scripts play clips.
9. Script-facing methods on `Tween`, `TweenHandle`, `TweenClip` and
   `TweenSequence` touch only the resource they are given, never the
   world or a static, so a script image's copy of this crate runs them
   safely on the host's resource. Each reports at once what it can check
   without the world; the rest surfaces at admission.
10. `TweenType` is a sealed marker; whether a type fits a target (RGBA colors, vector
    axes, effect amplitudes) is checked at run time (`TweenError::TypeMismatch`), as in C#.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app` (plugin, `Time`, fixed step),
  `acacia-curve` (`Ease` and `Curve`, re-exported), `acacia-value`,
  `acacia-events` (engine event queue), `acacia-script-time` (schedule
  order). Adapters add `acacia-audio`, `acacia-render2d`, `acacia-render3d` (material
  targets check and write through its `engine` override calls and `MaterialBindingLayouts`),
  `acacia-render` and `acacia-ui-api`; `profiler` adds `acacia-profiler`.
- Dependents: `acacia-runtime` (adds `TweenPlugin` in `src/plugins/base/domain.rs`),
  `acacia` (as `tweening`), `acacia-tween-ffi`, `acacia-tweening-editor`,
  `acacia-rendering2d-editor`, `acacia-rendering3d-editor`, `acacia-audio-session-editor`.

## Features

- `dimension-2d`, `dimension-3d`: transform targets and world-space writes;
  turned on by the `acacia` and `acacia-runtime` dimension features.
- `audio`, `camera-2d`, `camera-3d`, `material`: the matching adapters.
- `ui`: installs the `UIMotionPort` and orders the late advance between
  `UI_PRE_STYLE_SET` and `UI_STYLE_SET`. Turned on by the matching
  `acacia` and `acacia-runtime` package features and editors.
- `script-bridge`: managed callbacks and outputs (tracked in a
  generational `acacia-ffi-abi` `SyncHandleTable`), the binding decoder
  and managed observers; always on through `acacia-tween-ffi`.
- `profiler`: profiler scopes and gauges. `measurement`: per-stage
  counters for investigation builds. `test-fixtures`: mounts and compiles
  UI documents for the UI target tests.

## Testing

- `src/tests/` holds unit tests for the arena, placements, handles,
  outputs, runtime internals and the binding decoder.
- `tests/integration/` is the one shared integration binary (snapshots, `proptest`, audio and
  `camera_targets`). Each other file in `tests/` is its own binary: all but `ui_image_targets` install a
  counting global allocator (`camera_allocations` covers `camera-2d` and `camera-3d`; `allocations` also
  refuses large allocations to fail an install), and `ui_image_targets` holds the CSS image-position
  checks `tween.native-ui` runs by name. `benches/` holds `runtime_costs` and `admission_costs`.
- Steps: `breadth.acacia-tween`, `breadth.acacia-tween.dimension-3d`,
  `breadth.acacia-tween.profiler`, `tween.native`, `tween.native-material`,
  `tween.native-material-color` (by exact name), `tween.native-ui`,
  `tween.allocations-audio`, `tween.camera-2d`, `tween.camera-3d`,
  `tween.managed` (C# tests), `formal.reachability.benchmark-workloads`.

## Entry points

- `TweenPlugin`, added by `acacia-runtime`; `engine::WorldTween`, `engine::clip_play` and `engine::sequence_play` to start playbacks from engine code.
- `Tween` (`to`, `delay`, `position`, `rotation`, `scale`, `uniform_scale`, `float`, `color`, `kill_all`, `active_count`), `TweenClip::play`, `TweenSequence::play` and the `TweenHandle` controls, for scripts.
- `engine` and hidden C ABI/editor modules: `runtime::control`, `runtime::session`, `runtime::preview`, `runtime::direct`, `wire`, `output`.
- `script`: opt-in script surface re-exporting the `Tween` service, tween clips, handles, settings, targets, effects, and the `TweenType` marker.
