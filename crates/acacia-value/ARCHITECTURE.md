# acacia-value

The dynamic value type that properties, animation tracks, tweens,
materials and UI styles share, with its fixed shape set, lengths and the
one interpolation rule per shape.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Value`, the tagged union of the thirteen value kinds, and
  `ValueShape`, the kind a property or track declares.
- Owns `Length` and `LengthUnit` (pixels or percent).
- Owns the interpolation rule of every shape (`interpolate` and the
  `lerp_*`, `slerp_quat`, `blend_color` and `step` helpers), so every
  consumer blends values the same way.
- Holds no world, no I/O and no registry; builds with and without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `value` | `Value`: `shape`, `default_for`, `is_finite`, `is_valid`, the `as_*` accessors and `From` conversions |
| `shape` | `ValueShape` (`ALL`, `is_continuous`, `is_discrete`, `as_str`), `Length`, `LengthUnit` |
| `interpolate` | `interpolate` and the per-shape helpers |
| `src/script.rs` | Explicit opt-in script API re-exports (`Value`, `ValueShape`, `Length`, `LengthUnit`) |

## Key types

- `Value`: one value of one shape. `Int` holds an `i64` and `Float` an
  `f64`; `from_f32`, `from_i32` and `from_u32` promote losslessly. The
  `as_*` accessors return `None` on a shape mismatch and never convert
  between shapes; `as_finite_f32` also refuses values that overflow
  `f32`.
- `ValueShape`: a `#[repr(u8)]` enum in a fixed declaration order, with
  snake_case names through serde and `as_str`. `is_continuous` holds for
  float, vectors, quaternion, color and length.
- `Length`: a value with a `LengthUnit`; `Length::px` and
  `Length::percent` build one.

## Flow

A reader that blends two values calls `interpolate` (or
`Value::interpolate`). Continuous shapes blend: floats and vectors
linearly, quaternions by shortest-path slerp, colors in linear light and
back to sRGB, lengths linearly when their units match. Everything else,
including two values of different shapes, goes through `step`, which
returns the first value below `t` 0.5 and the second from there.

## Invariants and decisions

1. Every blend returns its endpoints exactly at `t` 0 and 1.
2. `slerp_quat` normalizes both inputs and steps instead when either is
   non-finite or near zero length.
3. `is_finite` checks every numeric component, through nested lists.
   `is_valid` adds the shape rule that a quaternion has a nonzero length;
   a `Color` holds channels from 0 to 1 by construction.
4. `Value::default_for` gives each shape's zero: false, 0, zero vectors,
   the identity quaternion, `Color::default`, a zero pixel length, a
   default `AssetId`, 0, an empty string and an empty list.
5. The crate is `no_std` with `alloc` when `std` is off and has no
   `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Workspace: `acacia-core` (for `AssetId` and `Color`), without default
  features. External: `glam` and `serde`, without `std`.
- `acacia-ui-api` depends on it, and `dependency_contract` limits that
  crate's first-party closure to `acacia-api-desc`, `acacia-binary`,
  `acacia-core`, `acacia-curve`, `acacia-derive`, `acacia-ecs`,
  `acacia-events`, `acacia-profiler`, `acacia-reflect` and this crate, so
  a dependency on any other first-party crate breaks that check.
- Dependents: `acacia-curve`, `acacia-events`, `acacia-render`,
  `acacia-material`, `acacia-vfx`, `acacia-tween`, the animation, UI and
  particle crates and their `-ffi` crates, `acacia-script-cs`,
  `acacia-build` and `acacia`.

## Features

- `std` (default): turns on `std` in `acacia-core`, `glam` and `serde`.

## Testing

- `src/tests/mod.rs`: shapes and defaults, shape and unit names,
  promotions and bounds, the `as_*` accessors of every shape, validity
  through lists and at the quaternion length threshold, exact endpoints,
  linear-light color, shortest-arc slerp, stepping on mismatch and JSON
  round trips of every shape.
- `breadth.acacia-value`.

## Entry points

- `script`: opt-in script surface re-exporting `Value`, `ValueShape`, `Length` and `LengthUnit`.
