# acacia-animation2d-ffi

The C ABI that C# scripts use for 2D animation: `extern "C"` exports over
`SpriteAnimator`, `Animator2D`, `SkeletonRenderer`, `SkeletonShadowCaster`,
`SocketAttachment2D`, `TransformAnimationTarget2D`, `SkeletonCollider`, and
`RagdollMapping2D` from `acacia-animation2d`.

Package: `acacia-animation2d`. Zone: runtime.

## Responsibilities

- Exports direct and owned playback for `SpriteAnimator` and multi-track
  skeletal playback, bone queries, checkpoints, and 2D ragdoll control for
  `Animator2D`.
- Exports checked read/write C ABI accessors for `SkeletonRenderer`,
  `SkeletonShadowCaster`, `SocketAttachment2D`,
  `TransformAnimationTarget2D`, `SkeletonCollider`, and `RagdollMapping2D`.
- Registers `SpriteAnimationClip`, `Skeleton2D`, `Skin2D`, `AnimationClip2D`,
  `AnimationGraph2D`, and `Montage2D` as requestable catalog asset types and
  probes managed component IDs 36 and 90..=96. Holds no animation logic of its
  own.

## Layout

| Module | Responsibility |
|---|---|
| `playback`, `queries`, `owned` | `SpriteAnimator` direct writes (`checked_write`), reads, and owned `PlaybackHandle` lifecycle |
| `assets2d`, `runtime_skin2d` | Loaded `AnimationClip2D`/`Skeleton2D` asset queries and runtime `RuntimeSkin2D` lifecycle over `RuntimeSkinTable2D` |
| `animator2d`, `animator2d_tracks`, `animator2d_graph`, `animator2d_montage`, `animator2d_pose` | `Animator2D` properties, asset/skin/graph bindings, typed/owned parameters, state playback channels, montages, multi-track playback/chaining/tuning, slot/bone/constraint overrides, point/bounding-box queries, checkpoints, and 2D ragdoll transitions |
| `animator2d_access` | The reads and checked writes every `Animator2D` export goes through, and the overlay of the animator a script sees |
| `skeleton_renderer` | `SkeletonRenderer` color, dark tint, fill, sort layer/order, visibility, premultiplied alpha, `TextureRef` override, per-slot tints, and separator slots |
| `components2d` | `SkeletonShadowCaster`, `SocketAttachment2D`, `TransformAnimationTarget2D`, `SkeletonCollider`, and `RagdollMapping2D` reads and checked writes |
| `refusal` | Records an `Animator2DError`, `SpritePlayError` or `RuntimeSkin2DError` as the typed refusal C# throws |
| `ffi_helpers` | Shared UTF-8, bool-byte, and asset-UUID boundary codecs |
| `commands` | `Animation2dCommand`, deferred owned playback, track, and ragdoll commands applied in `src/commands/apply.rs` |
| `registration` | `register`: command handler, 2D animation asset type registrations, component probe (36, 90..=96), and export retention |

## Key types

- `Animation2dCommand`: one variant per deferred sprite or skeletal write.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is wrapped in `acacia_ffi_abi::guard`
   and listed in `domain_ffi_exports!` in `src/lib.rs`.
2. Component property writes validate immediately through `checked_write`,
   updating the script overlay on deferred paths so same-frame reads observe
   them, and never discarding validation errors.
3. Owned playback calls write an immediately valid `PlaybackHandle` on both
   immediate and deferred paths; a gone target reads `TargetLost` and an
   unknown handle reads `Unknown`.
4. `acacia_animator2d_ragdoll_transition` checks `engine::HAS_PHYSICS_2D` so
   builds without `acacia-physics2d` refuse with `MissingRequiredComponent`.
5. `RuntimeSkin2D` FFI ids come from a process-unique `SyncHandleTable` of
   `RuntimeSkinOwnerRef2D` (`Weak` world store + slot handle): operations on a
   dropped world answer `NotReady` (`WorldDropped`), cross-world handles fail
   with `InvalidArgument`, `acacia_runtime_skin2d_finalize` works from any GC
   finalizer thread without a bound world and retains entries pinned by a
   bound `Animator2D` or checkpoint, and `acacia_runtime_skin2d_release`
   (`Dispose`) removes the entry immediately.
6. The parameter setters and getters of `Animator2D` take the number that
   `acacia-animation-ffi` interned the name as; owned parameters and
   `acacia_animator2d_parameter_kind` take the name, as does
   `acacia_animation_graph2d_parameter_kind`, which asks a loaded graph.
7. Reads and checks of an animator borrow it. The first deferred write of a
   dispatch other than a parameter set copies the animator into the overlay,
   and later writes change that copy. A parameter set before that copy exists
   only notes its value (`ParameterAccess`); making the copy brings the noted
   values in and later sets go to the copy, so the two never both hold one.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-animation-core`,
  `acacia-animation-ffi`, `acacia-app`, `acacia-curve`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-loader`, `acacia-core`, `glam`, `uuid`.
- Dependents: `acacia-runtime`, `acacia-animation3d-ffi` (`test-fixtures`).

## Testing

- `src/tests/mod.rs` (direct sprite playback), `src/tests/owned.rs` (owned
  sprite playback), `src/tests/catalog.rs` (all six 2D animation asset
  types are requestable), `src/tests/skeletal.rs` (skeletal exports, component
  probes, cross-world and unbound-finalizer `RuntimeSkin2D` lifecycle),
  `src/tests/parameters.rs` (parameter exports by interned name, the newest
  deferred write winning, and the allocations of reads and writes),
  `src/tests/component_reads.rs` (the allocations of the other component reads
  and of a deferred sprite play), and
  `src/tests/graph.rs` (`AnimationGraph2D` parameters, state channels,
  `Montage2D`, and deferred script overlay semantics).
- `benches/animation2d_parameters.rs` (`scripting-animation2d-parameters` in
  `benchmarks.toml`) counts a float set and get on a crowd.
- Steps: `breadth.acacia-animation2d-ffi`;
  `animation.identity.invalidated-handle.sprite`,
  `animation.native-managed.owner-gone.sprite-release` and
  `animation.native-managed.owner-gone.sprite-target` run `tests::owned`
  tests by exact name.

## Entry points

- The C exports declared in `crates/acacia-bindgen/api/sprite_animator.toml`,
  `animation2d_skeleton.toml`, and `animation2d_components.toml`, kept linked
  by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
- `register`, called by `acacia-runtime` from
  `crates/acacia-runtime/src/package_ffi.rs`.
