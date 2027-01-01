# acacia-physics-rapier

The Rapier simulation core both physics backends share: one `RapierCore`
written as macros and instantiated over `rapier2d` and `rapier3d`, with the
entity maps, cleanup, contact events and query helpers around it.

Package: `acacia-physics`. Zone: runtime.

## Responsibilities

- Owns the Rapier world state and the bidirectional maps between ECS
  entities and Rapier body, collider and joint handles.
- Owns what both backends do the same way: removing dead entities,
  stepping the pipeline, clearing the forces a step used, turning
  narrow-phase pairs into Enter, Stay and Exit events, building query
  filters, depenetration.
- Holds no components, systems or plugins. `acacia-physics2d-rapier` and
  `acacia-physics3d-rapier` wrap `RapierCore` in their backends, which
  implement `PhysicsBackend2D` and `PhysicsBackend3D`.

## Layout

| Module | Responsibility |
|---|---|
| `backend_core` | `define_rapier_core_impl!`: `RapierCore`, `combine_rule`, `body_type_to_rapier`, `interaction_groups`, insert, lookup, remove, `cleanup_dead_live`, `step_pipeline`, `collect_events` |
| `backend_queries` | `define_rapier_queries_impl!`: `query_membership_predicate`, `build_query_filter`, `query_pipeline`, `depenetrate_bvh` |
| `dim2`, `dim3` | Each expands both macros over its Rapier crate and holds the conversions of maths types (`vec2_to_rapier`, `pose_from_pos_angle`, `quat_to_rapier`, `isometry_to_rapier`, ...) |
| `common` | Entity packing (`entity_to_u64`, `pair_key`, `ordered_pair`), `max_toward`, `configure_joint_limits_and_motor` |
| `plugin` | `with_node_registry_or_insert` and `MissingNodeComponentRegistryError` for the plugins' descriptor registration |
| `proof_macros` | `define_rapier_group_proofs!` and `define_rapier_query_proof!`, Kani proof bodies the backends instantiate |

## Key types

- `RapierCore`: the Rapier sets, pipeline, broad and narrow phase, the
  entity maps, the active collision and trigger pair sets that events
  are diffed against, and each moving body's velocity as the last step
  began. `dim2::RapierCore` and `dim3::RapierCore` are two
  expansions of one definition.

## Flow

1. A backend's sync inserts bodies, colliders and joints through
   `RapierCore`, which records the entity for each handle.
2. `cleanup_dead_live`, the one sweep of both dimensions, removes every
   body, collider and joint whose entity is absent from the
   `PhysicsLiveEntities` the dimension crate collected, reporting an Exit
   for each active pair that involved a removed body.
3. `step_pipeline` records the linear velocity of every awake, non-fixed
   body, steps Rapier with the given gravity, then clears the forces and
   torques of the bodies that hold one.
4. `collect_events` walks the narrow phase's contact and intersection
   pairs, compares them with the active sets to produce Enter or Stay,
   and reports pairs that ended as Exit; the backend builds its event
   type through the closures it passes. A continuing pair at rest is
   passed by before its contact points are read. A collision's relative
   velocity is the second entity's recorded velocity minus the first's.

## Invariants and decisions

1. Each piece of Rapier logic exists once. Macros, not generics, share it,
   because `rapier2d` and `rapier3d` are distinct crates with distinct
   types.
2. Pair keys use `entity_to_u64`, which keeps the generation, so a
   recycled entity index never continues an old pair.
3. Collision layers map to Rapier groups with `InteractionTestMode::And`,
   matching `CollisionFilter::allows`; the default filter is membership 1
   and mask all. The Kani proofs check this mapping and the query
   predicate.
4. Removing a body reports Exit for its active pairs before the pairs are
   dropped, so a despawn ends every contact a reader saw begin. Rapier
   removes the body's joints with it, and their entities lose their
   handles in the same call, so a joint is built again with its bodies.
5. Cleanup and event passes reuse scratch sets kept on `RapierCore`
   instead of allocating them every step.
6. Relative velocity comes from the velocities recorded before the step,
   not from the bodies after it: the solver has already stopped bodies
   that met, so it would read how they left, not how fast they hit. A
   collider without a body, and a sleeping or fixed body, counts as
   still.
7. A force or torque set on a body acts for one step in both dimensions,
   because `step_pipeline` clears it. A body that holds none is not
   borrowed mutably: Rapier goes over every mutably borrowed body again in
   its next step.
8. A collider is at rest when it has no body, or its body is fixed or
   asleep after the step. A collision or trigger pair of two colliders at
   rest sends no Stay: nothing about it changed, and its events were most
   of what a sleeping body cost. The pair stays in its active set, so a
   body that wakes gets Stay again without a second Enter, and a pair
   that ends while at rest still gets its Exit. Rapier puts a kinematic
   body to sleep too, once it stands still.
9. `depenetrate_bvh` resolves overlaps deeper than `1e-5` (ignoring float
   noise on flush contacts) by `penetration + skin_width` so shallow
   overlaps at or below `skin_width` do not stall the character shape
   cast. When single-shot GJK contact stops early with `dist >= -1e-5`
   on a shallow curved-shape overlap, it queries Parry's contact manifold
   to recover exact depth and normal before falling back to
   `project_point` for an engulfed origin.

## Dependencies

- `acacia-physics-core`, `acacia-core`, `acacia-ecs`, `acacia-app`;
  `rapier2d` and `rapier3d` (pinned) behind the dimension features.
- Dependents: `acacia-physics2d-rapier`, `acacia-physics3d-rapier`.

## Features

- `2d` and `3d`: compile `dim2` with `rapier2d` and `dim3` with
  `rapier3d`. `acacia-physics2d-rapier` turns on `2d`,
  `acacia-physics3d-rapier` turns on `3d`.
- `parallel-pipeline-2d` and `parallel-pipeline-3d` turn on their
  dimension and nothing else in this crate; `acacia-physics3d-rapier`'s
  `parallel-pipeline` turns on the 3D one together with the `parallel`
  feature of `rapier3d`.

## Testing

- `src/tests/mod.rs`: the entity helpers always; `dim2_tests` and
  `dim3_tests` (cleanup, events, relative velocity, scratch reuse,
  depenetration, a force lasting one step, a removed body's joints, a
  dead joint's sweep) only with `2d` and `3d`.
- `src/tests/resting_pairs.rs`: one scene expanded over both dimensions
  for the events of a pair that falls asleep, wakes, ends or keeps an
  awake body.
- Steps: `breadth.acacia-physics-rapier`, with `2d` and `3d`. The proof
  macros run through the rapier backends in `kani.classification`.

## Entry points

- The two macros, expanded in `dim2` and `dim3`; the proof macros,
  expanded under `cfg(kani)` in the rapier backends.
