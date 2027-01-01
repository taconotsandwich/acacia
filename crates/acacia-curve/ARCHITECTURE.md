# acacia-curve

The easing functions and keyed curves that scripts, tweens, UI
transitions, animation and camera blends share, over the plain math
types and the dynamic `acacia_value::Value`, the cubic segment
`acacia-spline`'s splines evaluate through, and `FloatCurve`, the asset
of one scalar curve that other assets and node fields reference.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Ease`: linear, 30 Penner functions and a spring (the 32 built-ins),
  parameterized back and elastic, cubic-bezier with CSS presets, and steps.
- Owns `Curve<T>`: keys with optional tangents, handle weights and a
  per-key `Ease`, sampled `Step`, `Linear`, `CubicSpline` (Catmull-Rom) or
  `CubicHermite`, continued past each end by a `CurveExtrapolation`;
  `ValueCurve` is `Curve<Value>`. `EaseWire` is an `Ease`'s 20-byte wire form.
- Owns `CubicSegment`, the one cubic Bezier segment under every curve
  kind: Hermite and Catmull-Rom keys, `Ease::CubicBezier`, spline
  segments, Terrain2D outlines, gizmo Beziers and glTF cubic splines;
  `catmull_rom_handle` is the handle every Catmull-Rom point takes.
- Owns `FloatCurve`, the `acacia.curve.floatcurve` asset holding one
  `Curve<f32>`, and its saved document; `acacia-loader` loads it.
- Holds no clock or playback state. Builds with and without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `ease` | `Ease`, `EaseDirection`, `StepPosition`, `EaseWire`; evaluation, names, built-in indices |
| `ease::slope` | Each ease's slope: the derivative of its value with respect to progress |
| `curve` | `Curve<T>`, `CurveKey`, `CurveKeyIter`, `CurveInterpolation`, `CurveExtrapolation`, `CurveBacking`, `MAX_CURVE_KEYS`; segment search, `bake`, serde |
| `curve::sampling` | `CurveKeySource`, `CurveSegmentHint`, `sample_keys`, `sample_keys_derivative` and `wrap_time`: the one sampler of values and rates, inside the keys and past them |
| `curve::value` | `CurveValue` and its impls for `f32`, `f64`, `Vector2`, `Vector3`, `Vector4`, `Quaternion`, `Color` and `Length`; the `f64` Hermite and Catmull-Rom segments and rates of each `f32` lane |
| `curve::value::dynamic` | `CurveValue` for `Value`, read as the typed shape its keys hold |
| `segment` | `CubicSegment` and its `SegmentPoint` and `SegmentScalar` bounds: value, derivative, de Casteljau split, the time-to-parameter solver and turning points, and `catmull_rom_handle`; private, named through `engine` |
| `asset` | `FloatCurve` and its saved document: `type`, `schema` and `curve`, the curve's own serde form; private, read through `engine` |
| `engine` | Cross-crate compressed-backing, wire-codec, raw-byte enum decode, normalized-curve validation and critical-point helpers; names `CubicSegment`, `catmull_rom_handle`, `hermite_slope` and the sampler for other engine crates; reads `FloatCurve` |
| `error` | `CurveError` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Ease`: `evaluate` clamps finite input to 0..1 and returns 0 for
  non-finite input; `from_name` reads names, `BUILT_IN_ALL` lists them.
- `Curve<T>`: lossless keys or an `Arc<dyn CurveBacking<T>>`
  (`engine::curve_from_compressed`, for `acacia-animation3d`'s ACL clips);
  `try_evaluate` refuses non-finite time and empty curves.
- `CurveExtrapolation`: `Clamp` (default) holds the end, `Loop` and
  `PingPong` repeat, `LoopWithOffset` also shifts each repeat by the keyed
  rise, `Linear` follows the end slope.
- `CurveValue`: what a key type supplies: zero, finiteness, step, lerp,
  Catmull-Rom and Hermite evaluation, and its `Rate` with `segment_rate`
  and `advance`; `Value` blends through `acacia_value::interpolate`.
- `CurveKey<T>`: `in_weight` and `out_weight` set how far its Hermite
  handles reach, a third of the segment when unset.
- `CurveError`: why a key list, an easing or a wire value is refused.
- `CubicSegment<T>`: four control points over `f32`, `f64` or the script vectors.
- `FloatCurve`: an immutable asset; `curve()` is all a script reads.

## Flow

`sample` calls `sample_keys`. A time past the keys is first placed by the
extrapolation on its side: a repeat maps it into the keyed range (and
counts repeats for `LoopWithOffset`), and `Linear` keeps the distance from
the end key. Inside the keys, `Step` takes the held key directly; otherwise
`find_segment_by` binary-searches the segment and its fraction, the left
key's `Ease` reshapes the fraction, and the interpolation mode blends the
neighbouring keys. `Linear` and `CubicSpline` ask the `CurveKeySource` for
values and the eases of the segment's two keys; `CubicHermite` and
`segment_rate` ask for whole keys. `CubicSpline` and `CubicHermite` build a
`CubicSegment` per `f32` lane in `f64` and read it at the fraction.
`curve_sample_near` first checks the segment its `CurveSegmentHint` names
and the ones beside it, and takes this path when none is the one a search
finds, so its values have the bits of `sample`'s whatever the hint holds.
`segment_rate` (through the ease's `slope`) and `advance` shift a repeat
and follow a line. `sample_derivative` calls `sample_keys_derivative`,
which places the time the same way and reads `segment_rate` there, negated
in a backwards `PingPong` repeat.

## Invariants and decisions

1. Every public way to build a `Curve` sorts its keys and refuses two at
   one time, non-finite or overflowing Hermite keys, more than
   `MAX_CURVE_KEYS` and weights outside 0..=1; `Curve::normalized` also
   needs ends at 0 and 1. The fields are private, so a curve stays checked.
2. Deserialization refuses non-finite times, bad eases and weights, then
   sorts; keys at one time load and hold. Human-readable formats omit `Linear` and
   `Clamp`, and a compressed curve serializes its decoded keys.
3. `EaseWire` tags are the built-in indices with parameters as raw `f32`
   bits; the scripting and tween C ABIs and `acacia-ui-api` read them.
4. Outside the crate an `Ease` with parameters comes only from a checked
   constructor, wire or saved form: its variants are `#[non_exhaustive]`.
5. No `unsafe` code (`forbid(unsafe_code)`).
6. An unweighted Hermite or a Catmull-Rom segment is read at the key
   fraction directly: its time axis is linear. A segment either of whose
   keys sets a weight, and `Ease::CubicBezier`, solve their time axis
   with `CubicSegment::parameter_at`.
7. Curve segments of `f32` values are evaluated in `f64` lanes and
   rounded once, so Hermite overflow checks and extrema see the exact
   cubic.
8. Non-finite times, a single key, keys at one time and infinite end
   slopes hold; their rate, a `Step` curve's and a `Clamp` side's are zero.
9. `Curve<Color>` with `Step` is the gradient of hard color bands; there
   is no gradient type.
10. A `FloatCurve` document is schema 0 and refuses any other schema, type
    or key. It samples the same in C#: its keys pass `Curve::new`, the rule
    C# `Curve<float>` checks, and a key with both an ease and a tangent is
    refused, since a C# key holds one of them. No keys is allowed, as in
    C#. Nothing outside a document read builds one.

## Dependencies

- Workspace: `acacia-core` and `acacia-value`, without default features.
  External: `glam`, `libm`, `serde`, `thiserror`.
- `dependency_contract` keeps `acacia-ui-api`'s closure to shared
  descriptor crates, so this crate never depends on `acacia-node`.
- Dependents: `acacia-tween`, `acacia-ui`, `acacia-ui-api`, `acacia-ui-style`,
  `acacia-animation3d`, `acacia-vfx`, `acacia-audio-spatial`, `acacia-terrain`,
  `acacia-gizmos`, `acacia-node`, `acacia-spline`, `acacia-loader`, the model importers,
  `acacia-scripting-ffi`, `acacia-tween-ffi` and `acacia`.

## Features

- `std` (default): turns on `std` in the dependencies that have it.

## Testing

- `src/tests/mod.rs`: Penner and spring endpoints, CSS presets and steps,
  validation, Hermite and per-key eases, `ValueCurve` over every shape,
  Catmull-Rom and slerp, serde, and `proptest` properties.
- `src/tests/ease.rs`: wire bytes, names, closed forms, parameterized
  eases, the bezier solver, critical points.
- `src/tests/curve.rs`: wire bytes, keys, baking, splines and Hermite per
  value shape, validation, critical points. `src/tests/segment.rs`:
  control points, derivatives, split, parameter solver, turning points.
- `src/tests/slope.rs`: ease slopes. `src/tests/extrapolation.rs`: each
  extrapolation over interpolations and value shapes, `wrap_time` and
  serde. `src/tests/weights.rs`: weighted handles, slopes, turns, serde.
  `src/tests/derivative.rs`: rates against finite differences, per
  extrapolation and value shape, and stepped color bands.
  `src/tests/asset.rs`: `FloatCurve` documents. `src/tests/segment_hint.rs`:
  searches a hint saves, and its reads against fresh ones (`proptest`).
- Step: `breadth.acacia-curve`.

## Entry points

- `script`: opt-in script surface re-exporting `Curve`, `CurveError`, `CurveExtrapolation`, `CurveInterpolation`, `CurveKey`, `CurveKeyIter`, `Ease`, `EaseDirection`, `FloatCurve` and `StepPosition`.
- `engine`: cross-crate engine plumbing for compressed curve backings, `EaseWire` encoding/decoding, raw wire enum conversions, normalized-curve validation, ease and curve critical points, `hermite_slope`, the `CubicSegment` that `acacia-spline`, `acacia-terrain`, `acacia-gizmos`, `acacia-gltf` and `acacia-tweening-editor` evaluate through, `catmull_rom_handle`, which `acacia-spline`'s `Auto` points take, `curve_sample_near` and `CurveSegmentHint`, which `acacia-animation3d` samples playing clips with, and `sample_keys`, `sample_keys_derivative` and `wrap_time`, which `acacia-scripting-ffi` samples C ABI keys with; `read_float_curve`, which `acacia-loader`'s `FloatCurveLoader` reads with.
