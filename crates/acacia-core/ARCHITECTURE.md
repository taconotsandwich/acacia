# acacia-core

The bottom layer of the engine: the ids, bounds, poses, colors and shared
enums that crates, node files, saves, the C ABI and C# agree on, and the
shims that let all of it build without `std`.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns value types that cross crate boundaries: identities (`AssetId`, `AssetRef`, `Entity`, `EntityId`,
  `ClockId`), bounds and poses (`Rect`, `Aabb3D`, `RectInt`, `BoundsInt`, `Frustum`, `NodePose2D`,
  `NodePose3D`), solid shapes (`Sphere`, `Capsule`, `OrientedBox`, `Triangle`, `Circle`), `Color` and
  `Color32`, and the enums several domains share, so they agree on one definition: `BodyType` serves the
  physics crates, `acacia-navigation2d` and `acacia-bindgen`; `ShaderBackend` serves `acacia-build`,
  `acacia-shader-aot` and `acacia-editor-shaders`.
- Owns the scalar helpers games call (`acacia_math`), the twin of C# `AcaciaMath`.
- Owns deterministic primitives whose output is stored or compared across
  machines and backends: FNV-1a (`hash`), SplitMix64 mixing (`random`), the `SeededRandom` stream and value
  `Noise`, the `AssetId` derivations, `DependencyGraph` ordering and `SlotTable` generations.
- Owns the playback contract every animator shares (`playback`).
- Owns `RingBuffer`, a bounded first-in, first-out buffer, `OverflowPolicy`, `ObjectPool`, a value pool, and `WorkerPool`.
- Re-exports the component registry types of `acacia-reflect` (`ComponentRegistry`, `ComponentTypeId`, `ComponentInfo`, ...).
- Owns the setting model (`setting`): `SettingSchema` and `SettingField` (with `former_names`), `SettingValue`, `SettingBlock`, `SettingOverride` and `SettingError`, which zones and other override layers share.
- Builds with and without `std` (default on). Holds no world, systems, plugins, I/O or logging.

## Layout

| Module | Responsibility |
|---|---|
| `__private` | Hidden support for engine crates: `collections` (std maps, or `hashbrown`), `sync` (`lock_api` locks over `parking_lot`, or the spin locks in `src/__private/raw_lock.rs`, and `Once`), `panic` (unwind helpers), `playback` (raw `PlaybackHandle` conversions), `fresh_uuid` |
| `asset_id` | `AssetId`, typed `AssetRef<T>`, the `Resource` and `Asset` traits, `AssetTypeId` |
| `asset_resolution` | `resolve_asset_reference`: the assigned asset if available, else the project default, else built-in |
| `asset_state` | `AssetState`, a runtime handle's residency and loading state |
| `texture_ref` | `TextureRef`, a `Copy`, non-owning name for one whole texture: nil, an imported or render texture asset id, or runtime or render texture handle bits, with no `serde`; `TextureKind`; `From<AssetRef<T>>` for the `engine::TextureAssetType` seal |
| `mesh_ref` | `MeshRef`, a `Copy`, non-owning name for one mesh: nil, a mesh asset id or runtime mesh handle bits; `MeshKind`; `From<AssetRef<T>>` for the `engine::MeshAssetType` seal |
| `acacia_math` | Scalar helpers, in radians: clamped `lerp`, `inverse_lerp` and `remap`, `smooth_step`, `smooth_damp`, the angle helpers, `lerp_unclamped`, `move_towards`, `repeat`, `ping_pong`, `approximately` |
| `vector`, `vector_int`, `bool_vector`, `quaternion`, `matrix4x4`, `matrix3x2` | The maths types scripts use: `Vector2`, `Vector3`, `Vector4`, `Vector2Int`, `Vector3Int`, `BVec2`, `BVec3`, `Quaternion`, `Matrix4x4` and `Matrix3x2`, named and shaped as their C# twins, most of them in `System.Numerics`. `tuple_serde` stores each as glam stores its counterpart |
| `rect`, `aabb3d`, `rect_int`, `bounds_int`, `frustum`, `ray`, `ray2d` | Float and integer bounds; `Frustum` (six named planes; `from_view_proj` assumes `[0, 1]` clip-space depth), `Plane`, `Ray` and `Ray2D`. `Ray` intersects boxes, oriented boxes, planes, spheres and triangles, `Ray2D` rects, circles and segments; `acacia-collections` and editor picking use `Ray::intersect_aabb`. `Rect` is the one 2D float bound: origin and size, empty when a side is negative. An `Aabb3D` whose `min` passes its `max` on an axis is empty, as `Aabb3D::EMPTY` is. `Plane` holds `normal.dot(p) + d = 0`, the convention of its C# twin `System.Numerics.Plane` |
| `sphere`, `capsule`, `oriented_box`, `triangle`, `circle` | Solid shapes with containment and closest points; `Triangle` also has its normal and area, `OrientedBox` its corners |
| `geometry` | `Geometry2D` (closest point on a segment, polygon signed area and winding, even-odd containment, convex hull) and `Geometry3D` (closest points on and between segments); `acacia-terrain2d` winds shape outlines with it |
| `range_int` | `RangeInt`, a start and a length |
| `node_pose`, `skin` | `NodePose2D` and `NodePose3D`, with `to_matrix` (scale, then rotation, then position) and `NodePose3D::from_matrix`; `SkinInfluence` (one joint and its weight) and `SkinInfluences`: one flat list with a count of up to 255 per vertex, each vertex strongest first and summing to 1, or left as given when it has no weight. Decoding checks the stored form again (counts, weights from 0 to 1, order), so bytes of another shape fail as `SkinInfluencesError` |
| `color` | `Color` (sRGB floats from 0 to 1 with `to_linear` and `from_linear` over a `Vector4`, HSV, `lerp`), `Color32` (bytes, `#RRGGBBAA` hex), the conversions between them, signed `f32`/`f64` sRGB transfer functions and Oklab conversions (`libm`) |
| `clock` | `ClockId`, a validated clock name of at most `MAX_CLOCK_NAME_LEN` bytes |
| `entity`, `window_id` | `Entity`, `EntityId`, `ArchetypeId`, `EntityMeta`; a script receives entities and cannot make one; `WindowId`, the name of one of the game's windows, which `acacia-window` gives out and a script can read but not make |
| `slot_map` | `SlotTable<T>`, generational slot storage |
| `ring_buffer`, `object_pool` | `RingBuffer<T>`, a first-in, first-out buffer of at most a fixed number of values, and `OverflowPolicy`; `ObjectPool<T>`, values made once and handed out again, with get, release and destroy hooks |
| `worker_pool` | With `std`: `WorkerPool`, threads started by its first job (one fewer than the cores, within its bound) that run jobs in queue order; `JobHandle<T>`, polled with `is_finished` or blocked on with `wait`, whose drop before its job starts keeps the job from running; `JobPanicked`, the answer of a job that panicked, whose worker goes on. A pool that starts no thread queues nothing, and its callers run the job themselves |
| `dependency_graph` | `DependencyGraph` over dense indices, with a stable topological order |
| `hash`, `random` | `const fn` FNV-1a (32 and 64 bit, streaming `Fnv1a64`) and SplitMix64 with 24-bit unit floats |
| `noise` | `Noise`: seeded lattice value noise and fBm in 2D and 3D, in [-1, 1); C# `Acacia.Engine.Mathematics.Noise` gives the same bits. `acacia-vfx` curl noise and the terrain `NoiseTool` sample it |
| `seeded_random` | `SeededRandom`: a seeded SplitMix64 stream of integers, unit floats, ranges, points in and on the unit circle and sphere, and rotations; C# `Acacia.Engine.Mathematics.SeededRandom` draws the same values |
| `graphics`, `physics`, `graph`, `cursor`, `compression` | Shared enums: backend and device preferences, `ShaderBackend`, `ShadowCastingMode`, texture and gizmo modes; `BodyType`, `CombineMode`, `PhysicsEventPhase`; graph ports and `DiagnosticSeverity`; `CursorLockMode`; `PackCompression` |
| `persistence`, `task` | `task`: `Task<T, E>`, the pollable handle of an async operation, and `TaskHandle`, the driver a backend gives it. `persistence`: `PersistenceError`, `SaveDocument`, `SavePayload`, `SaveThumbnail`, `SaveSlotInfo`, `SaveMetadata`, `SaveReadResult`, `SaveStorageAvailability`, `SaveStorageStatus`, `AutoSaveConfig` and `RawAutoSaveConfig` with their start, completion and failure callbacks (`AutoSaveFailedCallback`), `SaveTask` (`Task` with `PersistenceError`), `OptionsChangedHandle`, `PersistenceFieldSchema`, `PersistenceTypeSchema`, `validate_slot_name` and `MAX_SLOT_NAME_LEN`. Only the engine builds a `SaveReadResult`, a `SaveSlotInfo` or an `OptionsChangedHandle`, through `engine` |
| `setting` | `SettingSchema`, `SettingField`, `SettingValueKind`, `SettingValue`, `SettingRange`, `SettingEnumValue`, `SettingBlend`, `SettingOverride<T>`, `SettingBlock`, `SettingError`, `SettingErrorCode`; a field is its name and default plus `with_*` options; its `former_names` resolve to it on lookup |
| `playback` | `PlaybackTable` and its handle, owner, result and status types; `src/playback/inspection.rs` holds `PlaybackRow` and `PlaybackHistory` |
| `engine` | `ToGlam` and `ToScript` (`src/engine/glam_bridge.rs`) turn a script maths value into its glam counterpart and back, `glam_slice` and `script_slice` read a slice of vectors as the other without a copy, and `unsigned_size` and `script_size` convert a size that cannot be negative; `EntityBits` makes and takes apart an `Entity`, `setting_block_values_mut` writes the fields of a `SettingBlock`, and `src/engine/shapes.rs` makes shapes and colors from engine numbers without the script constructors' checks (`aabb3d`, `rect`, `rect_between`, `ray`, `frustum`, the clamping `color`), checks a `Color` that C# memory holds (`checked_color`) and lists the planes of a `Frustum`; `VIEW_2D_DEPTH` (2D ortho half-depth); cross-crate raw FFI/wire conversions (`asset_id_*`, `window_id_from_raw`, `*_from_u8`, `playback_*_from_raw`) and `task_from_handle`; `TextureRefParts` with `texture_ref_parts` and `texture_ref_from_parts`; `texture_ref_to_wire` and the checked `texture_ref_from_wire` (`TextureRefWireError`), the one wire form of a `TextureRef` (the C# `TextureKind` byte, handle bits, asset id) that the C ABI and the gizmo command stream share; the `TextureAssetType` seal |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `AssetId`: a UUID naming an asset. `AssetId::NIL` means none; the `Default` id is a fresh one, not nil.
  `AssetRef<T>` is an `AssetId` typed by the `Asset` it names and serializes as the bare id, so
  components store references in node files. `AssetTypeId` numbers asset types in first-use order, so it
  is valid only within one process.
- `Entity` and `EntityId`: the runtime handle (index and generation in a `u64`) and the UUID that node
  files and saves store. `acacia-ecs` keeps the mapping and an `EntityMeta` per slot.
- `ClockId`: a `Copy` clock name; `ClockId::GAME` and `ClockId::REAL` are built in; `acacia_app::Time` keys its clocks by it.
- `PlaybackTable`: one animator's playbacks, used by `acacia-animation2d` and `acacia-animation3d`.
  `PlaybackRow` and `PlaybackHistory` are the form every animator answers inspection in, so a reader
  needs no animator crate.
- `DependencyGraph`: collapses duplicate edges and takes the lowest ready index first.
  `has_unique_topological_order` tells a scheduler whether a graph has parallel work. Used by
  `acacia-ecs`, `acacia-import`, `acacia-net` and `acacia-audio-source-graph`.
- `SlotTable<T>`: non-zero generations (`1..=u32::MAX` or a bounded range via `with_generation_range`); slots retire at the upper bound without wrapping.
- `RingBuffer<T>`: index 0 is the oldest value; a push to a full buffer
  drops the oldest under `OverwriteOldest` and hands the value back under
  `Error`. Scripts reach it and `ObjectPool` through `acacia::collections`.
- `ObjectPool<T>`: `get` reuses the latest released value first; `release` keeps at most `max_size` values,
  destroys the rest and refuses a value when none is out. Dropping the pool destroys what it holds.
- `Task<T, E>`: an async operation's result, polled without blocking or a script context; dropping it
  detaches the operation. It is `Sync` for any `Send` output, so a script can hold one.
- Save slots are named: `validate_slot_name` accepts 1 to `MAX_SLOT_NAME_LEN` lowercase ASCII letters,
  digits, `-` and `_`. A save carries the game's data version (its type's version) and an optional
  `SaveThumbnail` of RGBA8 pixels, top row first, whose size `SaveThumbnail::new` checks.

## Flow

A playback's identity moves through `PlaybackTable` in order. The caller gets a handle from
`PlaybackTable::issue` at once, under read-only world access, while its script command is still deferred;
the handle reads `Active` until the request applies. The animator then calls `begin` with the caller's
`PlaybackOwner`, records the outcome with `finish` and what still shows with `set_contribution`: a
cancelled playback can still be fading out. `release` and `release_owner` give handles up; a released
playback that ends lands in a short reclaimed list, so `reclaimed_since` can tell an inspector how it
ended. Animators report their tables as `PlaybackRow`s, and `PlaybackHistory::observe` turns two readings
into `Started` and `Ended` events.

## Invariants and decisions

1. `AssetId::subasset` (UUID v5 over `acacia://asset/{parent}#{fragment}`) and `AssetId::from_stable_name` (SHA-256 of the name, shaped as a version 5 UUID) name stored data: imported subassets and staged project settings. Neither derivation may change. `from_stable_name` must match the managed `AssetId.FromStableName` in `dotnet/Acacia/Engine/AssetId.cs` byte for byte; a golden test pins it.
2. Without `std`, fresh ids are not random. `fresh_uuid` mixes the seed from `set_fresh_id_seed` (zero by default) with a counter: v4-shaped, distinct within a run, and the same sequence for the same seed. With `std` they come from the operating system and the seed is ignored.
3. The crate is `no_std` with `alloc` when `std` is off, kept so by the lints `clippy::std_instead_of_core`, `std_instead_of_alloc` and `alloc_instead_of_core`. Engine crates that build without `std` take maps, locks, `Once` and panic catching from `__private`. Without `std`, `catch_unwind` runs the closure directly: bare targets abort on panic.
4. The only `unsafe` code is the `lock_api` implementations in `src/__private/raw_lock.rs` and the slice conversions in `src/engine/glam_bridge.rs`, whose types are checked to have one layout.
5. Zero never names a live thing: generation 0 is never a live `Entity` (`EntityBits::PLACEHOLDER` has it) or `SlotTable` entry, `PlaybackHandle` 0 is `INVALID` and `PlaybackOwner` 0 is `NONE`.
6. `PlaybackTable` keeps the first terminal result. A result stays queryable until its handle or owner is released or more than `PLAYBACK_RESULT_RETENTION` newer results have ended, then reads `Unknown`; `PlaybackHistory` keeps `PLAYBACK_HISTORY_CAPACITY` events. The table is plain serde data, so a snapshot restores it exactly, and `is_valid` rejects decoded tables it could not have produced.
7. `hash`, `random` and `DependencyGraph::topological_order` give the same result on every platform and run. `random` is shared by CPU simulation, `acacia-water` and `acacia-lightbake` so backends agree bit for bit.
8. `acacia_math` and C# `AcaciaMath` give one answer: both test suites check every row of `testdata/mathematics/scalar_helpers.tsv`.
9. `SeededRandom` and its C# twin draw the same bits for the same seed. They use only integer mixing, 24-bit unit floats and correctly rounded float operations: sphere and circle points come from rejection sampling and one square root, never trigonometry. `testdata/mathematics/random.tsv` pins the sequence for both languages; changing a draw changes every seeded result built on it.
10. `Noise` is a pure function of point and seed, built the same way: an integer lattice hash, the quintic fade and plain lerps, with octaves clamped to `1..=8`. Seed 0 is the field `acacia-vfx` curl noise always used. `testdata/mathematics/noise.tsv` pins samples for both languages.
11. `Ray` and `Ray2D` normalize their direction, so intersections return the entry distance in world units. A ray that starts inside a solid shape hits it at 0. Planes and triangles are hit from either side.
12. Scripts see Acacia's maths types and engine code computes with glam; the two meet at the script-facing edge through `ToGlam` and `ToScript`, at most a copy of the components. A script matrix multiplies row vectors, so `a * b` applies `a` first, as in C#; its rows are glam's columns, so both are the same memory.
13. Shapes, bounds, rays and `Color` hold only numbers their constructors take: each has a `new` that panics on a NaN, an infinity, a negative size or radius, a zero ray direction or a channel outside 0 to 1, and deserializing refuses the same. Fields are private where a write could break that. Engine code whose numbers come from a running world makes them through `engine`, which never panics.

## Dependencies

- Workspace: `acacia-reflect` only. External: `glam` (no-std with `libm`), `uuid`, `serde`, `thiserror`,
  `sha2`, `hashbrown`, `lock_api`, `spin` and `portable-atomic`; `parking_lot` with `std`.
- Every other engine crate builds on this one, so it depends on none of them.
- Most workspace crates depend on it directly, many with `default-features = false`; `acacia-boot`'s `std` feature turns `acacia-core/std` on.

## Testing

- Unit tests in `src/tests/`, with `proptest` for `asset_id` and `entity`. `src/tests/seeded_random.rs`
  and `src/tests/noise.rs` replay `testdata/mathematics/random.tsv` and `noise.tsv`, which the C#
  `SeededRandomTests` and `NoiseTests` replay too. `tests/integration/main.rs` holds the fresh-id tests; the sequence and seed tests compile only without `std`.
- `breadth.acacia-core` runs the default build; with `--no-default-features`,
  `breadth.acacia-core.fresh-ids` runs the integration tests and `fast.acacia-core.no-std-lib` the unit tests.
- Named steps run single `playback` tests by name: `animation.playback.retained-results.core`, `animation.identity.stale-completion.passed-over`, `animation.identity.invalidated-handle.foreign`, and `animation.inspection.{playback,history}.*`; renaming breaks them.

## Entry points

- `set_fresh_id_seed`: bare-metal boot entropy (`Host::boot` in `acacia-boot`).
- `script`: opt-in script surface re-exporting core value, entity, asset (`Asset`, `AssetIdParseError`, `Resource`), clock (`ClockId`, `ClockIdError`), texture (`TextureRef`, `TextureKind`), persistence (`SaveTask`, `PersistenceError`, `OptionsChangedHandle`) and playback types, `Task`, the maths types, `SeededRandom`, `RangeInt`, `Noise`, the solid shapes, `Ray2D`, and `Geometry2D` and `Geometry3D`. `hash` and `random` are engine-only: no script item names them.
