# acacia-spline

The splines scripts, terrain and the editor share: `Spline2D` and
`Spline3D`, paths through points sampled by fraction or distance, and the
node components that carry them.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `Spline2D` and `Spline3D`: points with in/out tangents and a
  `SplineTangentMode`, open or closed, a roll per 3D point; position,
  tangent and rotation by fraction or distance, length, closest point and
  split. `SplineData<T>` holds a follower's per-point values beside a
  spline.
- Owns `SplineTangentMode`, the one tangent mode type of both splines,
  their C ABI and their saved form.
- Owns the splines as node components: their world registration, their
  node descriptors under the saved keys `acacia.curve.Spline2D` and
  `acacia.curve.Spline3D`, and the 2D point table codec that Terrain2D
  saves its own points with.
- Evaluates every segment through `acacia-curve`'s `CubicSegment`; holds
  no curve math of its own. Builds with and without `std`.
- Gives Rust scripts `Spline2D::of` and `Spline3D::of`, the twins of C#
  `Spline2D.Of` and `Spline3D.Of`: a copy of a node's spline, read
  through the script context.

## Layout

| Module | Responsibility |
|---|---|
| `spline2d`, `spline3d` | `Spline2D`, `SplineNearest2D`, `Spline3D`, `SplineNearest3D`; sampling, closest point, split; `of` with `native-scripts` |
| `point` | `SplinePoint2D`/`3D` and `SplineTangentMode`, serde by field and mode name |
| `path` | The math both splines share: handles per mode, segments, Gauss-Legendre length, distance inversion, closest point, split; `MAX_SPLINE_POINTS` |
| `data` | `SplineData<T>` |
| `node` | `install_splines`, the two node descriptors, the `Points`/`Closed` codec and the 2D point table fields |
| `engine` | `MAX_SPLINE_POINTS`, `spline_tangent_mode_from_u8`, `spline_segment_at`, `spline2d_segment`, and the `node` functions for other engine crates |
| `error` | `SplineError` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Spline2D`/`Spline3D`: world components with no public fields;
  `with_points` refuses non-finite values and more than
  `MAX_SPLINE_POINTS`. A `Linear` point's handles sit on it (straight
  toward a linear neighbour), `Auto` takes Catmull-Rom handles through
  `acacia-curve`'s `catmull_rom_handle`, `Broken` reads its
  tangents as they are and `Continuous` reads them turned onto one line,
  the direction halfway between them, each at its own length.
- `SplineError`: why a spline refused its points.

## Flow

A sample `locate`s the segment of a fraction (each segment an equal
share, clamped open, wrapped closed) or of a distance (Newton on the arc
length) and reads its `CubicSegment`. A node load calls the descriptor's
decoder, which reads the `Points` tables and `Closed` and builds the
spline through `with_points`; a save, with `authoring`, writes them back.

## Invariants and decisions

1. A 3D spline's rotation faces +Z along the tangent with +Y toward world
   up (world +X for a vertical tangent), turned by the lerped roll.
2. The descriptor keys keep the `acacia.curve` prefix: they seed the
   descriptor ids saved node files hold, so changing them breaks every
   saved spline.
3. A point table's missing key takes its zero value and `Linear`; a mode
   names one of `Linear`, `Auto`, `Continuous` and `Broken`.
4. `install_splines` and both register functions are idempotent; the
   composition roots call `install_splines` right after the node runtime
   so the descriptors keep their declaration order.
5. The crate sits above `acacia-node`, so it derives no `NodeComponent`
   and registers its descriptors by hand. It holds no C ABI: the spline
   exports are `acacia-spline-ffi`'s, a crate above this one.
6. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Workspace: `acacia-curve` for `CubicSegment`, `SegmentPoint` and
  `catmull_rom_handle`; `acacia-node`, `acacia-api-desc`, `acacia-binary`,
  `acacia-ecs` and `acacia-core` for the components and descriptors;
  `acacia-script-host` (`native-scripts`) for `ScriptCtx`; all without
  default features. External: `glam`, `libm`, `serde`, `thiserror`.
- Must not depend on `acacia-spline-ffi`, which depends on it.
- Dependents: `acacia-terrain2d`, `acacia-terrain2d-editor`,
  `acacia-terrain2d-ffi`, `acacia-spline-ffi`, `acacia-runtime`,
  `acacia-boot`, `acacia-import`, `acacia-build`, `acacia-editor-manifest`,
  `acacia-editor-host`, `acacia-editor-runtime`, `acacia-rendering-editor`,
  `acacia-lightbake` and `acacia`; the terrain2d integration tests.

## Features

- `std` (default): turns on `std` in the dependencies that have it.
- `dimension-2d`, `dimension-3d` (default): register that dimension's
  spline component and descriptor; `dimension-2d` also compiles the 2D
  point table codec.
- `authoring`: the descriptors' encoders and default values, for the
  editor, the importer and the build tool.
- `native-scripts`: `Spline2D::of` and `Spline3D::of`; the `script`
  feature of `acacia` turns it on.

## Testing

- `src/tests/spline2d.rs`, `spline3d.rs`: modes, wrap and clamp, length
  against a polyline, distance, closest point against brute force, split,
  roll, validation, segments and serde.
- `src/tests/node.rs`: each descriptor's round trip, the point table
  codec, malformed tables, and a node file holding both splines saved,
  canonicalized and loaded back against its saved text.
- `src/tests/script.rs`: `of` in a `ScriptHarness` copies each spline,
  leaves the component as it was when the copy changes, and is `None` on
  a node without one or a dead one; the self dev-dependency turns
  `native-scripts` on for tests.
- Steps: `breadth.acacia-spline`.

## Entry points

- `script`: the spline types and their enums, re-exported by the
  `curves` module of `acacia`.
- `Spline2D::of`, `Spline3D::of`: game Rust scripts, through
  `acacia::curves`.
- `engine::install_splines`: called after the node runtime by
  `acacia-runtime`, `acacia-boot`, `acacia-build`, `acacia-editor-manifest`
  and the editor, viewport and bake worlds.
- `engine::register_spline2d_node_descriptor` and
  `register_spline3d_node_descriptor`: `acacia-import`'s authoring
  registry, which attributes each to the packages of its dimension.
