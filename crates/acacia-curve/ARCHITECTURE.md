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
- Owns `Curve<T>`: keys with optional tangents, handle weights and a
  per-key `Ease`, sampled with `Step`, `Linear`, `CubicSpline` (Catmull-Rom) or
  `CubicHermite` interpolation, and continued before its first key and
  after its last by a `CurveExtrapolation` each; `ValueCurve` is
  `Curve<Value>`.
- Owns `EaseWire`, the fixed 20-byte form of an `Ease` that the C ABI and
  the UI ABI pass.
- Owns `CubicSegment`, the one cubic Bezier segment under every curve
  kind: Hermite and Catmull-Rom keys, `Ease::CubicBezier`, Terrain2D
  outlines, gizmo Beziers and glTF cubic splines build its points.
- Holds no clock or playback state. Builds with and without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `ease` | `Ease`, `EaseDirection`, `StepPosition`, `EaseWire`; evaluation, names, built-in indices |
| `ease::slope` | Each ease's slope: the derivative of its value with respect to progress |
| `curve` | `Curve<T>`, `CurveKey`, `CurveKeyIter`, `CurveInterpolation`, `CurveExtrapolation`, `CurveBacking`, `MAX_CURVE_KEYS`; segment search, `bake`, serde |
| `curve::sampling` | `CurveKeySource`, `sample_keys`, `sample_keys_derivative` and `wrap_time`: the one sampler of values and rates, inside the keys and past them |
| `curve::value` | `CurveValue` and its impls for `f32`, `f64`, the glam vectors, `Quat`, `Color` and `Length`; the `f64` Hermite and Catmull-Rom segments and rates of each `f32` lane |
| `curve::value::dynamic` | `CurveValue` for `Value`, read as the typed shape its keys hold |
| `segment` | `CubicSegment` and its `SegmentPoint` and `SegmentScalar` bounds: value, derivative, de Casteljau split, the time-to-parameter solver and turning points; private, named through `engine` |
| `engine` | Cross-crate compressed-backing, wire-codec, raw-byte enum decode, normalized-curve validation and critical-point helpers; names `CubicSegment`, `hermite_slope` and the sampler for other engine crates |
| `error` | `CurveError` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Ease`: one easing function. `evaluate` clamps finite input to 0..1 and
  returns 0 for non-finite input; `try_evaluate` validates first.
  `from_name` reads variant names and CSS keywords.
- `Curve<T>`: lossless keys or an `Arc<dyn CurveBacking<T>>`
  (`engine::curve_from_compressed`), which `acacia-animation3d` uses for its ACL clips.
  `pre_extrapolation` and `post_extrapolation` say how `sample` and
  `sample_derivative` continue past the keys; `try_evaluate` refuses
  non-finite time and empty curves.
- `CurveExtrapolation`: `Clamp` (the default) holds the end value, `Loop`
  and `PingPong` repeat the keyed range, `LoopWithOffset` also shifts each
  repeat by the last key minus the first, and `Linear` follows the slope
  at the end key.
- `CurveValue`: what a key type supplies: zero, finiteness, step, lerp,
  Catmull-Rom and Hermite evaluation, and its `Rate` with
  `segment_rate` and `advance` for repeats and lines past the keys. The
  `Value` impl blends through `acacia_value::interpolate`.
- `CurveKey<T>`: `in_weight` and `out_weight` set how far its Hermite
  handles reach, a third of the segment when unset.
- `CurveError`: why a key list, an easing or a wire value is refused.
- `CubicSegment<T>`: four control points over `f32`, `f64` or glam vectors.

## Flow

`sample` calls `sample_keys`. A time past the keys is first placed by
the extrapolation on its side: a repeat maps it into the keyed range (and
counts repeats for `LoopWithOffset`), and `Linear` keeps the distance
from the end key. Inside the keys, `Step` takes the held key directly;
otherwise `find_segment_by` binary-searches the segment and its fraction,
the left key's `Ease` reshapes the fraction, and the interpolation mode
blends the neighbouring keys. `CubicSpline` and `CubicHermite` build a
`CubicSegment` per `f32` lane in `f64` and read it at the fraction.
`segment_rate` (through the ease's `slope`) and `advance` shift a repeat
and follow a line. `sample_derivative` calls `sample_keys_derivative`,
which places the time the same way and reads `segment_rate` there,
negated in a backwards `PingPong` repeat.

## Invariants and decisions

1. `Curve::new` sorts keys by `f32::total_cmp`, so lookup is total and
   never panics. `try_new` and `try_normalized` instead refuse unsorted,
   duplicate-time, non-finite or overflowing Hermite keys and more than
   `MAX_CURVE_KEYS` or weights outside 0..=1; `try_normalized` also
   requires endpoints at 0 and 1, as tween curves do.
2. Deserialization refuses non-finite times, bad eases and weights, then
   sorts through `Curve::new`. Human-readable formats omit a `Linear`
   interpolation and a `Clamp` extrapolation; a compressed curve
   serializes its decoded keys.
3. `EaseWire` tags reuse the built-in indices (`BUILT_IN_ALL` is in tag
   order) and carry parameters as raw `f32` bits; the scripting and tween
   C ABIs and `acacia-ui-api` read them, so a tag changes only together
   with every reader.
4. `Ease::back`, `elastic`, `cubic_bezier` and `steps` validate their
   parameters; `validate` checks an `Ease` built from fields directly.
5. No `unsafe` code (`forbid(unsafe_code)`).
6. An unweighted Hermite or a Catmull-Rom segment is read at the key
   fraction directly: its time axis is linear. A segment either of whose
   keys sets a weight, and `Ease::CubicBezier`, solve their time axis
   with `CubicSegment::parameter_at`.
7. Curve segments of `f32` values are evaluated in `f64` lanes and
   rounded once, so Hermite overflow checks and extrema see the exact
   cubic.
8. `Clamp` samples as a curve without extrapolation does. Non-finite
   times, a single key, keys at one time and infinite end slopes hold,
   and their rate, a `Step` curve's and a `Clamp` side's are zero.
9. `Curve<Color>` with `Step` is the gradient of hard color bands; there
   is no gradient type.

## Dependencies

- Workspace: `acacia-core` and `acacia-value`, without default features.
  External: `glam`, `libm`, `serde`, `thiserror`.
- `dependency_contract` limits the first-party closure of `acacia-ui-api`
  to `acacia-api-desc`, `acacia-binary`, `acacia-core`, this crate,
  `acacia-derive`, `acacia-ecs`, `acacia-events`, `acacia-profiler`,
  `acacia-reflect` and `acacia-value`.
- Dependents: `acacia-tween`, `acacia-ui`, `acacia-ui-api`, `acacia-ui-style`,
  `acacia-animation3d`, `acacia-vfx`, `acacia-audio-spatial`, `acacia-terrain`,
  `acacia-gizmos`, the model importers, `acacia-scripting-ffi`,
  `acacia-tween-ffi` and `acacia`.

## Features

- `std` (default): turns on `std` in `acacia-core`, `acacia-value`,
  `glam`, `serde` and `thiserror`.

## Testing

- `src/tests/mod.rs`: Penner and spring endpoints, CSS presets and steps,
  validation, Hermite and per-key eases, `ValueCurve` over every shape,
  Catmull-Rom and slerp, serde, and `proptest` properties.
- `src/tests/ease.rs`: wire bytes and names, closed forms, the
  parameterized eases, the bezier solver, and critical points.
- `src/tests/curve.rs`: wire bytes, keys, baking, linear pairs, splines and
  Hermite over every value shape, strict validation, critical points.
- `src/tests/segment.rs`: Hermite and Catmull-Rom control points, value,
  derivatives and split, the parameter solver, and turning points.
- `src/tests/slope.rs`: ease slopes. `src/tests/extrapolation.rs`: each
  extrapolation over interpolations and value shapes, `wrap_time` and
  serde. `src/tests/weights.rs`: weighted handles, slopes, turns, serde.
  `src/tests/derivative.rs`: rates against finite differences, per
  extrapolation and value shape, and stepped color bands.
- `breadth.acacia-curve`.

## Entry points

- `script`: opt-in script surface re-exporting `Curve`, `CurveError`, `CurveExtrapolation`, `CurveKey`, `CurveKeyIter`, `Ease` and their enums.
- `engine`: cross-crate engine plumbing for compressed curve backings, `EaseWire` encoding/decoding, raw wire enum conversions, normalized-curve validation, ease and curve critical points, `hermite_slope`, the `CubicSegment` that `acacia-terrain`, `acacia-gizmos`, `acacia-gltf` and `acacia-tweening-editor` evaluate through, and `sample_keys`, `sample_keys_derivative` and `wrap_time`, which `acacia-scripting-ffi` samples C ABI keys with.
