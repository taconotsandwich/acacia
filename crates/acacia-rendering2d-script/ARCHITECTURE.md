# acacia-rendering2d-script

The Rust script extension surface of the 2D rendering package: sealed
`ScriptCtx`-backed camera operations (`Camera2DScriptExt`, `Camera2DError`)
that read screen size, pixel density and transforms through the script
context over `acacia-render2d`'s shared projection maths.

Package: `acacia-rendering2d`. Zone: runtime.

## Responsibilities

- Extends `acacia_render2d::Camera2D` via the sealed `Camera2DScriptExt`
  trait with `fit_viewport`, `world_to_screen_point` and
  `screen_to_world_point`, matching C# `Camera2D`.
- Delegates all projection and zoom calculations to `acacia-render2d`
  (`world_to_screen`, `screen_to_world`, `engine::camera_2d_fit_zoom`) so
  Rust scripts and the C ABI share one implementation.
- Holds no GPU state, components, systems or C ABI exports.

## Layout

| Module | Responsibility |
|---|---|
| `camera2d_ext` | Sealed `Camera2DScriptExt` trait, `Camera2DError`, and `ScriptCtx`-backed implementations for `Camera2D` |
| `src/engine.rs` | Seal supertrait (`Sealed`) implemented only for `acacia_render2d::Camera2D` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Camera2DScriptExt`: sealed extension trait on `acacia_render2d::Camera2D`.
- `Camera2DError`: error enum returned by `Camera2DScriptExt` operations.

## Invariants and decisions

1. `acacia-rendering2d-script` lives outside `acacia-render2d` because
   `acacia-script-host` with `ui` reaches `acacia-render2d` through
   `acacia-ui-mount`, so `acacia-render2d` cannot depend on
   `acacia-script-host` without a cycle.
2. Every world read and write goes through `ScriptCtx::get_on`,
   `get_on_mut` and `resource`, so a plugin image runs the same calls as
   the host and respects declared access.
3. Missing `ScreenSize`, `PixelsPerUnit`, or `PixelPerfectDefaults`
   resources fall back to their defaults and missing `WorldTransform2D`
   falls back to `Transform2D` or the origin, matching
   `acacia-rendering2d-ffi`.

## Dependencies

- `acacia-core`, `acacia-ecs` (`dimension-2d`), `acacia-render`
  (`default-features = false`), `acacia-render2d`, `acacia-script-host`
  (`std`), `glam`, `thiserror`. Dev: `acacia-script-host` (`test-harness`)
  and `acacia-script-rs`.
- Dependents: `acacia` under `acacia-rendering2d`.

## Testing

- `src/tests/camera2d_ext.rs` runs in a `ScriptHarness` covering
  `fit_viewport`, `world_to_screen_point` and `screen_to_world_point`
  round-trips, transform fallbacks and error refusals.
- Steps: `breadth.acacia-rendering2d-script`.

## Entry points

- `script`: `Camera2DError` and `Camera2DScriptExt`, re-exported by the
  `rendering2d` module of `acacia`.
