# acacia-animation3d-ffi

The C ABI that C# scripts use for 3D animation: `extern "C"` exports
over the `Animator3D` component and the assets of `acacia-animation3d`.

Package: `acacia-animation3d`. Zone: runtime.

## Responsibilities

- Exports animator properties and parameters, state and montage
  playback, 3D checkpoint capture, bone LOD, ragdolls, clip streaming,
  cadence, diagnostics, skeleton lookups and blend-shape weights. Holds
  no animation logic: every export reads or writes `acacia-animation3d`
  and `acacia-animation-core`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `parameters`, `graph`, `lod`, `skeleton` | Speed, update mode, clock, root motion, tags; parameters of an animator and of a loaded graph; graph binding; bone LOD; bones |
| `playback`, `state_playback`, `montage` | Play, follow, seek and stop; query and release `PlaybackHandle` results |
| `checkpoints`, `runtime`, `ragdoll`, `blend_shapes` | `acacia_animator3d_capture_checkpoint`; streaming, cadence, diagnostics; ragdolls; morph weights |
| `commands`, `conversions`, `registration` | `AnimationCommand` and its `apply`; `Ffi*` conversions; `register` |
| `ffi_types` | Includes `src/ffi_types_animation3d.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/animation.toml` |
| `test_fixtures`, `benchmarks` | Managed-test fixture exports; the `AnimationDispatchWorkload` and `AnimationParameterWorkload` benches |

## Key types

- `AnimationCommand`: one variant per write a script can defer.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`, under the same feature as its definition.
2. Property writes during script dispatch (`is_deferred`) validate
   immediately through `checked_write`, update the `Animator3D` overlay
   so same-frame reads observe them, and queue via `push_world_command`.
   Parameter writes and reads (`ParameterAccess` of
   `acacia-animation-ffi`) borrow the animator and take the number that
   crate interned the name as: a deferred set queues that number and its
   value and notes the value in a per-entity overlay of its own, which a
   parameter read consults before the animator. Other deferred writes become an
   `AnimationCommand` for `commands::apply`. A deferred play writes its
   handle at once (`engine::animator_issue_playback`), so handles keep
   call order; a refused play still gets a handle that reads `Rejected`.
3. A gone target reads `TargetLost` and an empty handle `Unknown`; a
   query never fails because a playback ended.
4. `acacia_animator3d_capture_checkpoint` issues handles in the shared
   `acacia-animation-ffi` checkpoint table under `CHECKPOINT_DOMAIN_3D`,
   backed by `acacia-animation-core`'s `AnimationCheckpoints` store and
   `before_dispatch` schedule hook. Ragdolls need
   `AnimationUpdateMode::Fixed`.
5. Montage play options, the root motion read, ragdoll transitions and
   state and the blend-shape rules go through `acacia-animation3d` and
   `acacia-animation-core` `engine` helpers, the one implementation of
   those checks for every script language. A blend-shape export maps a
   `BlendShapeError` to its status, records its text, and keeps it for
   `acacia_skinned_mesh_renderer_blend_shape_last_error`, which C#
   `BlendShapeException` reads. A morph target asset nothing has requested
   and the asset server cannot load reads `Missing`.

## Dependencies

- `acacia-animation-core`, `acacia-animation-ffi`, `acacia-animation3d`
  (`runtime`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `acacia-app`,
  `acacia-loader`, `acacia-binary`, `acacia-value`, `acacia-curve`.
  Dependent: `acacia-runtime`.

## Features

- `rendering3d`: the blend-shape exports, over `acacia-render3d`.
- `physics3d`: `acacia-animation3d`'s `physics` ragdoll coupling; without
  it every ragdoll transition is refused. A ragdoll's mapping is authored
  on the prefab, never through the C ABI.
- `test-fixtures`: the `acacia_test_animation_*` exports, which also load
  sprite clips through `acacia-animation2d` and `acacia-animation2d-ffi`,
  and with `rendering3d` `acacia_test_blend_shapes_attach`.
- `acacia-runtime` turns on all three; `benchmarks` exposes
  `AnimationDispatchWorkload` for `benches/animation_state_playback.rs`
  and `AnimationParameterWorkload` for `benches/animation_parameters.rs`.

## Testing

- `src/tests/`, a module per domain.
- Steps: `breadth.acacia-animation3d-ffi`;
  `animation.scheduling.feedback.call-order`,
  `animation.identity.invalidated-handle.montage`,
  `animation.native-managed.results.native-values` and
  `animation.native-managed.owner-gone.montage-*` run `playback::tests`
  by name; `formal.reachability.benchmark-workloads`.

## Entry points

- The C exports. `register` installs the command applier, component
  probe and loaded-clip query; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
