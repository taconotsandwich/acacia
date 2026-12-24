# acacia-animation2d-ffi

The C ABI that C# scripts use for sprite animation: `extern "C"` exports
over the `SpriteAnimator` component of `acacia-animation2d`.

Package: `acacia-animation2d`. Zone: runtime.

## Responsibilities

- Exports direct playback (play, pause, resume, seek, speed, clock), the
  `just_finished`, `current_frame`, `is_playing`, `time` and `progress`
  reads, and owned playback with handles that read their result. Holds no
  animation of its own.

## Layout

| Module | Responsibility |
|---|---|
| `playback`, `queries` | Direct playback writes (via `checked_write` and `push_world_command` with read-through overlay) and reads; `play` resolves the clip with `acacia_animation2d::engine::clip_handle` over the world's `AssetServer` and inserts a `SpriteAnimator` if the entity has none |
| `owned` | `acacia_sprite_animator_play_owned`, `stop_playback`, `query_playback`, `release_playback`, `release_playback_owner` |
| `commands` | `Animation2dCommand`, the deferred form of owned playback writes, applied in `src/commands/apply.rs` |
| `registration` | `register`: the command handler, the `SpriteAnimator` component probe and the export table |

## Key types

- `Animation2dCommand`: one variant per deferred write.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Direct playback writes during script dispatch validate immediately,
   update the `SpriteAnimator` overlay so same-frame reads observe them, and
   defer through `push_world_command`; owned playback writes defer as
   `Animation2dCommand`. Applying skips an entity that died meanwhile.
3. An owned play writes its handle at once, deferred or not, so it needs
   an existing `SpriteAnimator` to issue from; a refused request still gets a
   handle whose result reads `Rejected`.
4. A target that is gone reads `TargetLost` and a handle with nothing
   behind it reads `Unknown`; neither is an error status.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-loader`, `acacia-core`.
  Dependents: `acacia-runtime`, `acacia-animation3d-ffi` (`test-fixtures`).

## Testing

- `src/tests/mod.rs` (direct playback), `src/tests/owned.rs` (owned
  playback), `src/tests/catalog.rs` (the clip's asset type is requestable).
- Steps: `breadth.acacia-animation2d-ffi`;
  `animation.identity.invalidated-handle.sprite`,
  `animation.native-managed.owner-gone.sprite-release` and
  `animation.native-managed.owner-gone.sprite-target` run `tests::owned`
  tests by exact name.

## Entry points

- The C exports declared in `crates/acacia-bindgen/api/sprite_animator.toml`,
  kept linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
- `register`, called by `acacia-runtime` from
  `crates/acacia-runtime/src/package_ffi.rs`.
