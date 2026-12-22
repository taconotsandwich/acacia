# acacia-collections

Generic 3D spatial containers for game code: an octree map for range
queries, a static k-d tree for nearest-neighbour queries and a bounding
volume hierarchy for overlap and ray queries.

Package: `acacia-collections`. Zone: runtime.

## Responsibilities

- Owns `SpatialMap<T>`: values with an `Aabb3D`, queried by box, sphere or
  `Frustum` overlap, with `SpatialMapConfig` for the root bounds, leaf
  size and depth.
- Owns `KdTree<T>`: values at points, built once, queried by `nearest`,
  `k_nearest` and `within_radius`.
- Owns `BvhTree<T>`: values with an `Aabb3D` over the `parry3d` BVH,
  queried by box, sphere and `raycast`.
- Owns the generational handles `SpatialHandle` and `BvhHandle`.
- Holds no world and no ECS integration; `acacia-collections-ffi` exposes
  the containers to C#, and the `acacia` facade re-exports the crate as
  `collections`.

## Layout

| Module | Responsibility |
|---|---|
| `handle` | `SpatialHandle`, `BvhHandle`: generational index and generation handles |
| `engine` | Cross-crate raw FFI handle conversions (`spatial_handle_*`, `bvh_handle_*`) |
| `spatial_map` | `SpatialMap`, `SpatialMapConfig`; the octree storage in `src/spatial_map/octree.rs` and the traversals in `src/spatial_map/query.rs` |
| `kd_tree` | `KdTree`, `NearestResult`; construction in `src/kd_tree/build.rs`, search in `src/kd_tree/query.rs` |
| `bvh_tree` | `BvhTree`, `RayHit`; traversal in `src/bvh_tree/query.rs` |
| `src/script.rs` | Explicit opt-in script API re-exports, `RingBuffer` and `OverflowPolicy` from `acacia-core` among them |

## Key types

- `SpatialMap<T>`: a slot table indexed by the `u32` a `SpatialHandle`
  holds, and an octant table. `insert`, `insert_batch`, `remove`,
  `update`, `clear`, `rebuild`, and `query_aabb_into`, which fills a
  caller buffer.
- `KdTree<T>`: an arena of nodes with sentinel child links; `build` and
  `empty`; `within_radius_into` fills a caller buffer.
- `BvhTree<T>`: a slot table with a free list over a `parry3d` `Bvh`;
  `build`, `insert`, `insert_batch`, `remove`, `update`, `rebuild`.
- `NearestResult` and `RayHit`: a borrowed value with its squared
  distance or ray entry distance.

## Invariants and decisions

1. Handles are generational: removing an element bumps its slot's
   generation, so a stale handle returns `None` from `remove` and is
   ignored by `update` instead of reaching the slot's next occupant.
   `SpatialMap::rebuild` invalidates every outstanding handle.
2. `SpatialMap` places an element in the deepest octant whose single
   child contains it, so an element straddling a centre plane stays at
   the parent. Elements outside the root bounds stay at the root.
   Subdivision stops at `max_depth` (default 8) and splits past
   `max_leaf_elements` (default 16).
3. `KdTree` splits on the median along X, Y and Z in turn, so the tree is
   deterministic for a given input order; it is immutable, so moving
   points means a rebuild.
4. Every `BvhTree` mutation rebuilds the `parry3d` BVH at once, trading
   mutation throughput for tree quality and queries that never see a
   stale tree.
5. `k_nearest` orders by ascending squared distance and `raycast` by
   ascending entry distance; `within_radius` and the overlap queries are
   unordered.
6. No `unsafe` code (`forbid(unsafe_code)`); `no_std` with `alloc` when
   `std` is off.

## Dependencies

- Workspace: `acacia-core`, for `Aabb3D`, `Frustum` and the `RingBuffer`
  its script API re-exports, without default features. External: `glam`,
  `parry3d`, `smallvec`.
- Dependents: `acacia-collections-ffi` and the `acacia` facade, behind
  their `acacia-collections` features.

## Features

- `std` (default): `std` in `acacia-core`, `glam` and `parry3d`, and the
  `spade` feature of `parry3d`.

## Testing

- `src/tests/`: handle round trips and per-container unit tests for
  construction and queries, including the octree placement.
- `tests/integration/collections_phase_gate.rs`: seeded cross-checks of
  each container against brute force. `kd_tree_snapshot.rs`,
  `spatial_map_snapshot.rs` and `bvh_tree_snapshot.rs` in the same
  directory pin query results with `insta` snapshots.
- `breadth.acacia-collections`.

## Entry points

- `SpatialMap::new`, `KdTree::build`, `BvhTree::build`.
- `script`: opt-in script surface re-exporting the spatial containers, `SpatialMapConfig`, handles and query hits, and `RingBuffer` and `OverflowPolicy` from `acacia-core`, so they sit beside the C# `Collections` twins.
