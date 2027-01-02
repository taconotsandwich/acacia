# acacia-animation-ffi

Shared C ABI exports and package hooks for 2D and 3D animation: generational
handle-table ownership of `AnimationCheckpoint` tokens, `RootMotionMode`
conversions, and shared catalog asset request registration.

Package: `acacia-animation2d`, `acacia-animation3d`. Zone: runtime.

## Responsibilities

- Exports `acacia_animation_checkpoint_status`,
  `acacia_animation_checkpoint_restore` and
  `acacia_animation_checkpoint_release` over the generational `SyncHandleTable`
  of `acacia_animation_core::AnimationCheckpoint` handles.
- Exports `acacia_animation_intern_parameter_name`, whose number every 2D and
  3D animator parameter export takes in place of a name.
- Owns `parameter_access::ParameterAccess`, through which both animator FFI
  crates read and write parameters without a copy of the animator.
- Exposes `checkpoints::issue_domain` so 2D and 3D animator FFI crates issue
  checkpoint tokens bound to the calling world's `IssuedIds` resource.
- Turns the typed animation errors of both dimensions into the refusal a C#
  exception carries (`refusal::AnimationRefusal`).
- Registers `BoneMask` and `ParameterLayout` requestable catalog keys and the
  `before_dispatch` checkpoint schedule hook once for both animation packages.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `checkpoints` | `domain_ffi_exports!` table; `OWNERS` handle table, `IssuedIds`, `install`, `issue_domain` and the three checkpoint exports |
| `parameter_access` | `ParameterAccess` (`read`, `write`, `take_noted`) and `ParameterValue` |
| `refusal` | `AnimationRefusal`: the kind and code of a play, graph, montage section, ragdoll or checkpoint error, recorded with its text |
| `parameter_names`, `conversions`, `registration` | `acacia_animation_intern_parameter_name`; `RootMotionMode` <-> `FfiRootMotionMode`; `register` |
| `ffi_types` | Includes `src/ffi_types_animation.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/animation_core.toml` |

## Key types

- `IssuedIds`: world resource tracking issued handle ids so dropping a world
  releases all C# checkpoint pins belonging to that engine instance.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is listed in `domain_ffi_exports!`.
2. C# holds a generational `u64` id into `OWNERS`, never a native address, so a
   managed finalizer can call `acacia_animation_checkpoint_release` without an
   active world pointer, and cross-world access is rejected via `IssuedIds`.
3. `acacia-runtime` calls `register` at most once under
   `any(feature = "acacia-animation2d", feature = "acacia-animation3d")`.

4. A deferred parameter set queues its interned name and value and notes the
   value in a per-entity overlay of its own. A parameter read consults that
   before the animator, and both borrow the animator.

## Dependencies

- `acacia-animation-core`, `acacia-app`, `acacia-core`, `acacia-ecs`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`.
- Dependents: `acacia-runtime`, `acacia-animation2d-ffi`,
  `acacia-animation3d-ffi`.

## Testing

- Unit tests in `src/tests/` cover checkpoint lifecycle, generational handle
  invalidation, cross-world isolation, parameter name arguments, `RootMotionMode` round-trips and
  requestable asset catalog types.
- Covered by `breadth.acacia-animation-ffi`.

## Entry points

- `acacia_animation_checkpoint_status`, `acacia_animation_checkpoint_restore`,
  `acacia_animation_checkpoint_release`,
  `acacia_animation_intern_parameter_name`; `register`; `checkpoints::issue_domain`;
  `parameter_access`; `refusal::AnimationRefusal`.
