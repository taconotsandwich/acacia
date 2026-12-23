# acacia-curve

The easing functions, keyed curves and splines that scripts, tweens, UI
transitions, animation, camera blends and terrain share, over the plain
math types and the dynamic `acacia_value::Value`.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Ease`: linear, 30 Penner functions and a spring (the 32 built-ins),
  parameterized back and elastic, cubic-bezier with CSS presets, and steps.
- Owns `Curve<T>`: keys with optional tangents, handle weights and a
  per-key `Ease`, sampled `Step`, `Linear`, `CubicSpline` (Catmull-Rom) or
  `CubicHermite`, continued past each end by a `CurveExtrapolation`;
  `ValueCurve` is `Curve<Value>`. `EaseWire` is an `Ease`'s 20-byte wire form.
- Owns `Spline2D` and `Spline3D`: points with in/out tangents and a
  `SplineTangentMode`, open or closed, a roll per 3D point; position,
  tangent and rotation by fraction or distance, length, closest point and
  split. Each is also the ECS component a node carries; `SplineData<T>`
  holds a follower's per-point values beside it.
- Owns `CubicSegment`, the one cubic Bezier segment under every curve
  kind: Hermite and Catmull-Rom keys, `Ease::CubicBezier`, spline
  segments, Terrain2D outlines, gizmo Beziers and glTF cubic splines.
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
| `spline` | `Spline2D`, `Spline3D`, `SplinePoint2D`/`3D` and `SplineTangentMode` (serde by field and mode name), `SplineNearest2D`/`3D`, `SplineData`, `MAX_SPLINE_POINTS` |
| `spline::path` | The math both splines share: handles per mode, segments, Gauss-Legendre length, distance inversion, closest point, split |
| `engine` | Cross-crate compressed-backing, wire-codec, raw-byte enum decode, normalized-curve validation and critical-point helpers; names `CubicSegment`, `hermite_slope`, the sampler, the spline segment locator and `spline2d_segment` for other engine crates |
| `error` | `CurveError`, `SplineError` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Ease`: `evaluate` clamps finite input to 0..1 and returns 0 for
  non-finite input; `try_evaluate` validates; `from_name` reads names.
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
- `CubicSegment<T>`: four control points over `f32`, `f64` or glam vectors.
- `Spline2D`/`Spline3D`: no public fields; `with_points` refuses
  non-finite values and more than `MAX_SPLINE_POINTS`. A `Linear` point's
  handles sit on it (straight toward a linear neighbour), `Auto` takes
  Catmull-Rom handles, `Continuous` and `Broken` read their tangents.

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
negated in a backwards `PingPong` repeat. A spline sample `locate`s the
segment of a fraction (each segment an equal share, clamped open, wrapped
closed) or a distance (Newton on the arc length) and reads its
`CubicSegment`.

## Invariants and decisions

1. `Curve::new` sorts keys by `f32::total_cmp`, so lookup never panics.
   `try_new` and `try_normalized` refuse unsorted, duplicate-time,
   non-finite or overflowing Hermite keys, more than `MAX_CURVE_KEYS` and
   weights outside 0..=1; `try_normalized` also needs ends at 0 and 1.
2. Deserialization refuses non-finite times, bad eases and weights, then
   sorts through `Curve::new`; human-readable formats omit `Linear` and
   `Clamp`, and a compressed curve serializes its decoded keys.
3. `EaseWire` tags are the built-in indices with parameters as raw `f32`
   bits; the scripting and tween C ABIs and `acacia-ui-api` read them.
4. `Ease` constructors validate their parameters; `validate` checks one
   built from fields directly.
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
10. A 3D spline's rotation faces +Z along the tangent with +Y toward world
    up (world +X for a vertical tangent), turned by the lerped roll.

## Dependencies

- Workspace: `acacia-core`, `acacia-value` and optional `acacia-ecs`,
  without default features. External: `glam`, `libm`, `serde`, `thiserror`.
- `dependency_contract` keeps `acacia-ui-api`'s closure to shared
  descriptor crates, so this crate never depends on `acacia-node`.
- Dependents: `acacia-tween`, `acacia-ui`, `acacia-ui-api`, `acacia-ui-style`,
  `acacia-animation3d`, `acacia-vfx`, `acacia-audio-spatial`, `acacia-terrain`,
  `acacia-gizmos`, `acacia-node`, the model importers,
  `acacia-scripting-ffi`, `acacia-tween-ffi` and `acacia`.

## Features

- `std` (default): turns on `std` in the dependencies that have it.
- `ecs`: derives `Component` for the splines; `acacia-node` registers them.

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
- `src/tests/spline.rs`, `spline3d.rs`: modes, wrap and clamp, length
  against a polyline, distance, closest point against brute force, split,
  roll, validation, segments and serde. Step: `breadth.acacia-curve`.

## Entry points

- `script`: opt-in script surface re-exporting `Curve`, `CurveError`, `CurveExtrapolation`, `CurveKey`, `CurveKeyIter`, `Ease`, the spline types and their enums.
- `engine`: cross-crate engine plumbing for compressed curve backings, `EaseWire` encoding/decoding, raw wire enum conversions, normalized-curve validation, ease and curve critical points, `hermite_slope`, the `CubicSegment` that `acacia-terrain`, `acacia-gizmos`, `acacia-gltf` and `acacia-tweening-editor` evaluate through, `spline2d_segment`, which `acacia-terrain` flattens Terrain2D outlines with, and `sample_keys`, `sample_keys_derivative` and `wrap_time`, which `acacia-scripting-ffi` samples C ABI keys with.
