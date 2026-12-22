# acacia-curve

The easing functions and keyed curves that scripts, tweens, UI
transitions, animation and camera blends share, over the plain math types
and the dynamic `acacia_value::Value`.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Ease`: linear, the 30 Penner functions and a spring (the 32
  built-ins), parameterized back and elastic, cubic-bezier with the CSS
  keyword presets (`Ease::CSS_EASE`, `Ease::EASE_IN`, ...), and CSS-style
  steps.
- Owns `Curve<T>`: keys with optional tangents and a per-key `Ease`,
  sampled with `Step`, `Linear`, `CubicSpline` (Catmull-Rom) or
  `CubicHermite` interpolation; `ValueCurve` is `Curve<Value>`.
- Owns `EaseWire`, the fixed 20-byte form of an `Ease` that the C ABI and
  the UI ABI pass.
- Owns `CubicSegment`, the one cubic Bezier segment under every curve
  kind: Hermite keys, Catmull-Rom neighbours, `Ease::CubicBezier`, the
  Terrain2D outline, gizmo Beziers and the glTF importer's cubic splines
  all build its control points.
- Holds no clock and no playback state: callers sample at the time they
  choose. Builds with and without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `ease` | `Ease`, `EaseDirection`, `StepPosition`, `EaseWire`; evaluation, names, built-in indices |
| `curve` | `Curve<T>`, `CurveKey`, `CurveKeyIter`, `CurveInterpolation`, `CurveBacking`, `MAX_CURVE_KEYS`; segment search, sampling, `bake`, serde |
| `curve::value` | `CurveValue` and its impls for `f32`, `f64`, the glam vectors, `Quat`, `Color`, `Length` and `Value`; the `f64` Hermite and Catmull-Rom segments of each `f32` lane |
| `segment` | `CubicSegment` and its `SegmentPoint` and `SegmentScalar` bounds: value, derivative, de Casteljau split, the time-to-parameter solver and turning points; private, named through `engine` |
| `engine` | Cross-crate compressed-backing, wire-codec, raw-byte enum decode, normalized-curve validation and critical-point helpers; names `CubicSegment` and `hermite_segment` for other engine crates |
| `error` | `CurveError` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Ease`: one easing function. `evaluate` clamps finite input to 0..1 and
  returns 0 for non-finite input; `try_evaluate` validates first.
  `from_name` reads variant names and CSS keywords.
- `Curve<T>`: lossless keys or an `Arc<dyn CurveBacking<T>>`
  (`engine::curve_from_compressed`), which `acacia-animation3d` uses for its ACL clips.
  `sample` clamps outside the key range; `try_evaluate` refuses
  non-finite time and empty curves.
- `CurveValue`: what a key type supplies: zero, finiteness, step, lerp,
  Catmull-Rom and Hermite evaluation. The `Value` impl blends through
  `acacia_value::interpolate`.
- `CurveError`: the reasons a key list, an easing or a wire value is
  refused.
- `CubicSegment<T>`: four control points over `f32`, `f64` or the `f32`
  glam vectors. `hermite` and `catmull_rom` build the points; `value`
  and `derivative` evaluate at a parameter; `split` cuts it in two;
  `parameter_at` solves a rising scalar segment for the parameter that
  reaches a value; `turning_parameters` finds where an `f64` segment's
  derivative is zero.

## Flow

`sample` takes the held key directly for `Step` (`step_index`);
otherwise `find_segment` binary-searches the segment and its fraction,
the left key's `Ease` reshapes the fraction, and the interpolation mode
blends the neighbouring keys. `CubicSpline` and `CubicHermite` build a
`CubicSegment` per `f32` lane in `f64` and read it at the fraction. `sample_segment`, `find_segment_by` and
`step_index_by` expose the same steps for callers with their own key
storage.

## Invariants and decisions

1. `Curve::new` sorts keys by `f32::total_cmp`, so lookup is total and
   never panics. `try_new` and `try_normalized` instead refuse unsorted,
   duplicate-time, non-finite or overflowing Hermite keys and more than
   `MAX_CURVE_KEYS`; `try_normalized` also requires endpoints at 0 and 1,
   as tween curves do.
2. Deserialization refuses non-finite times and invalid eases, then
   sorts through `Curve::new`. Human-readable formats omit a `Linear`
   interpolation; a compressed curve serializes its decoded keys.
3. `EaseWire` tags reuse the built-in indices (`BUILT_IN_ALL` is in tag
   order) and carry parameters as raw `f32` bits; the scripting and tween
   C ABIs and `acacia-ui-api` read them, so a tag changes only together
   with every reader.
4. `Ease::back`, `elastic`, `cubic_bezier` and `steps` validate their
   parameters; `validate` checks an `Ease` built from fields directly.
5. No `unsafe` code (`forbid(unsafe_code)`).
6. A keyed Hermite or Catmull-Rom segment is read at the key fraction
   directly: its time axis is linear, so it needs no time-to-parameter
   solve. `Ease::CubicBezier` solves its time axis with
   `CubicSegment::parameter_at`.
7. Curve segments of `f32` values are evaluated in `f64` lanes and
   rounded once, so Hermite overflow checks and extrema see the exact
   cubic.

## Dependencies

- Workspace: `acacia-core` and `acacia-value`, without default features.
  External: `glam`, `libm`, `serde`, `thiserror`.
- `acacia-ui-api` depends on it, and `dependency_contract` limits that
  crate's first-party closure to `acacia-api-desc`, `acacia-binary`,
  `acacia-core`, this crate, `acacia-derive`, `acacia-ecs`,
  `acacia-events`, `acacia-profiler`, `acacia-reflect` and
  `acacia-value`.
- Dependents: `acacia-tween`, `acacia-ui`, `acacia-ui-api`,
  `acacia-ui-style`, `acacia-animation3d`, `acacia-vfx`,
  `acacia-audio-spatial`, `acacia-terrain`, `acacia-gizmos`, the model importers,
  `acacia-scripting-ffi`, `acacia-tween-ffi` and `acacia`.

## Features

- `std` (default): turns on `std` in `acacia-core`, `acacia-value`,
  `glam`, `serde` and `thiserror`.

## Testing

- `src/tests/mod.rs`: Penner and spring endpoints, CSS presets and steps,
  validation, Hermite and per-key eases, `ValueCurve` over every shape,
  Catmull-Rom and slerp, serde, and `proptest` properties.
- `src/tests/ease.rs`: wire bytes and names, closed forms between the
  endpoints, parameterized against built-in eases, the bezier solver, and
  critical points.
- `src/tests/curve.rs`: wire bytes, key iteration, baking, linear pairs,
  splines and Hermite segments over every value shape, strict
  validation, and Hermite critical points.
- `src/tests/segment.rs`: Hermite and Catmull-Rom control points, value,
  derivative and split, the parameter solver, and turning points.
- `breadth.acacia-curve`.

## Entry points

- `script`: opt-in script surface re-exporting `Curve`, `CurveError`, `CurveKey`, `CurveKeyIter`, `Ease` and their enums.
- `engine`: cross-crate engine plumbing for compressed curve backings, `EaseWire` encoding/decoding, raw wire enum conversions, normalized-curve validation, ease and curve critical points, `hermite_segment`, and the `CubicSegment` that `acacia-terrain`, `acacia-gizmos`, `acacia-gltf` and `acacia-tweening-editor` evaluate through.
