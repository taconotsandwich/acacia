# acacia-collections

Generic spatial containers for game code: quadtree and octree maps for
range queries, static 2D and 3D k-d trees for nearest-neighbour queries and
2D and 3D bounding volume hierarchies for overlap and ray queries.

Package: `acacia-collections`. Zone: runtime.

## Responsibilities

- Owns `SpatialMap3D<T>`: values with an `Aabb3D`, queried by box, sphere or
  `Frustum` overlap, with `SpatialMapConfig3D` for the root bounds, leaf
  size and depth.
- Owns `SpatialMap2D<T>`: values with a `Rect`, queried by rectangle or
  circle overlap, with `SpatialMapConfig2D`.
- Both maps also answer `query_point`, a first-hit `raycast` and
  `nearest`, the element whose bounds come closest to a point.
- Owns `KdTree2D<T>` and `KdTree3D<T>`: values at points, built once,
  queried by `nearest`, `k_nearest` and `within_radius`.
- Owns `BvhTree3D<T>`: values with an `Aabb3D` over the `parry3d` BVH,
  queried by box, sphere and point, by `raycast` for the first hit and
  `raycast_all` for every hit, and by `nearest`.
- Owns `BvhTree2D<T>`: values with a `Rect` over the `parry2d` BVH, with
  the same members, queried by rectangle, circle and point.
- Owns the generational handles `SpatialHandle` and `BvhHandle`.
- Holds no world and no ECS integration; `acacia-collections-ffi` exposes
  the containers to C#, and the `acacia` facade re-exports the crate as
  `collections`.

## Layout

| Module | Responsibility |
|---|---|
| `handle` | `SpatialHandle`, `BvhHandle`: generational index and generation handles |
| `engine` | Cross-crate raw FFI handle conversions (`spatial_handle_*`, `bvh_handle_*`) |
| `space` | The private `Space` trait: a dimension's point and bounds types and the operations the trees run on them, so each tree algorithm is written once |
| `spatial_map` | `SpatialMap2D`, `SpatialMap3D` and their configs; the region tree storage in `src/spatial_map/tree.rs` and the traversals in `src/spatial_map/query.rs`, the overlap walk and the best-first search, both generic over `Space` |
| `kd_tree` | `KdTree2D`, `KdTree3D`, `NearestResult2D`, `NearestResult3D` over the generic `PointTree`; construction in `src/kd_tree/build.rs`, search in `src/kd_tree/query.rs` |
| `bvh_tree` | `BvhTree2D`, `BvhTree3D`, `RayHit`; the slot table in `src/bvh_tree/store.rs` and the traversals in `src/bvh_tree/query.rs`, generic over the private `BvhSpace` in `src/bvh_tree/parry.rs`, which bridges each `Space` to its parry BVH |
| `src/script.rs` | Explicit opt-in script API re-exports, `RingBuffer`, `OverflowPolicy` and `ObjectPool` from `acacia-core` among them |

## Key types

- `SpatialMap2D<T>` and `SpatialMap3D<T>`: a `RegionTree` of a slot table
  indexed by the `u32` a `SpatialHandle` holds, and a node table where a
  split node's children sit next to each other. `new` and `build`,
  `insert`, `insert_batch`, `remove`, `update`, `clear`, `rebuild`.
- `KdTree2D<T>` and `KdTree3D<T>`: a `PointTree`, an arena of nodes with
  sentinel child links; `build` and `empty`.
- `BvhTree2D<T>` and `BvhTree3D<T>`: a `BvhStore`, a slot table with a
  free list over the `parry2d` or `parry3d` `Bvh`; `build`, `empty`,
  `insert`, `insert_batch`, `remove`, `update`, `rebuild`.
- Every multi-result query comes in two forms: one returns an iterator, and
  its `_into` twin clears a caller `Vec`, fills it and returns how many
  results there are, so a hot path reuses one buffer.
- `NearestResult2D`, `NearestResult3D` and `RayHit`: a borrowed value with
  its squared distance or ray entry distance. A k-d tree's nearest result
  is a stored point; a map's or BVH's is the closest point of the nearest
  element's bounds.

## Invariants and decisions

1. Handles are generational: a slot's generation moves on when its next
   element moves in, so a stale handle gets `None` from `remove` and
   `false` from `update` instead of reaching the slot's next occupant.
   Generations start at 1 and skip 0 when they wrap, so an all-zero handle
   names nothing. `clear` keeps the slots and their generations, so it
   makes every handle stale; `rebuild` keeps every handle good.
2. A spatial map places an element in the deepest quadrant or octant whose
   single child contains it, so an element straddling a centre line or
   plane stays at the parent. Elements reaching past the root bounds stay
   at the root, so every node below the root encloses what it holds and a
   query may skip a node its bounds rule out.
   Subdivision stops at `max_depth` (default 8) and splits past
   `max_leaf_elements` (default 16). Scripts set `max_depth` up to
   `u32::MAX`, so subdivision runs a worklist rather than recursing and
   leaves a node whole once no axis has its centre strictly between min
   and max: past `f32` precision, or where the centre overflows, a split
   would copy the node and coincident elements would split forever.
3. A k-d tree splits on the median along each axis in turn, so the tree is
   deterministic for a given input order; it is immutable, so moving
   points means a rebuild.
4. 2D and 3D share one region tree, one k-d tree and one BVH store,
   generic over the private `Space` trait, which `BvhSpace` extends with
   the calls into `parry2d` and `parry3d`; each public container only
   names its own point, bounds and result types.
5. Every BVH mutation rebuilds the parry BVH at once, trading mutation
   throughput for tree quality and queries that never see a stale tree.
   The rebuild hands parry compact leaf keys and maps them back to slots,
   since parry's one- and two-leaf builds assume keys from 0.
6. `k_nearest` orders by ascending squared distance and `raycast_all` by
   ascending entry distance; `within_radius` and the overlap queries are
   unordered. `k_nearest` caps `k` at the point count, so a huge `k`
   allocates no more than the tree holds.
7. A map's `raycast` and `nearest` search best first: a node whose bounds
   cannot beat the best element so far is skipped, which holds because
   every node below the root encloses what it holds. The root is always
   searched, since it keeps elements reaching past its bounds. Ray
   distances are in world units, whatever the direction's length, and a
   zero direction or a reach that is not positive hits nothing.
8. No `unsafe` code (`forbid(unsafe_code)`); `no_std` with `alloc` when
   `std` is off.

## Dependencies

- Workspace: `acacia-core`, for `Aabb3D`, `Rect`, `Frustum`, the `ObjectPool` and the `RingBuffer`
  its script API re-exports, without default features. External: `glam`,
  `parry2d` (`alloc` only), `parry3d`, `smallvec`.
- Dependents: `acacia-collections-ffi` and the `acacia` facade, behind
  their `acacia-collections` features.

## Features

- `std` (default): `std` in `acacia-core`, `glam` and `parry3d`, and the
  `spade` feature of `parry3d`.

## Testing

- `src/tests/`: handle round trips and per-container unit tests for
  construction and queries in both dimensions, including the region tree
  placement and seeded 2D cross-checks against brute force.
- `tests/integration/collections_phase_gate.rs`: seeded cross-checks of
  each container against brute force. `kd_tree_snapshot.rs`,
  `spatial_map_snapshot.rs` and `bvh_tree_snapshot.rs` in the same
  directory pin query results with `insta` snapshots.
- `breadth.acacia-collections`.

## Entry points

- `SpatialMap2D::new`, `SpatialMap3D::new` and their `build`,
  `KdTree2D::build`, `KdTree3D::build`, `BvhTree2D::build`,
  `BvhTree3D::build`.
- `script`: opt-in script surface re-exporting the spatial containers, their configs, handles and query hits, and `RingBuffer`, `OverflowPolicy` and `ObjectPool` from `acacia-core`, so they sit beside the C# `Collections` twins.
