# acacia-cloth

Position-based 3D cloth: particles and constraints generated from an
authored mesh, a fixed-step solver with capsule, sphere and self
contacts, and the deformed surface handed to the 3D renderer.

Package: `acacia-cloth`. Zone: runtime.

## Responsibilities

- Holds the `Cloth` component: the authored mesh, collider list, solver
  parameters and skinning coefficients, plus the particles, constraints
  and world-space colliders derived at runtime. Fields are crate-private;
  script accessors validate through `engine`, as the C ABI does.
- Derives particles, stretch constraints (one per unique edge) and bend
  constraints (one per interior edge shared by two triangles) from
  triangle topology.
- Advances active cloths on the fixed clock with position-based dynamics.
- Places the sphere or capsule `Collider3D` of every listed entity in
  world space each tick, from that entity's transform.
- With `runtime-render`: resolves the authored `Mesh` asset and hands
  simulated positions to `SkinnedMeshGpuStore`, so the GPU rebuilds
  normals and tangents into the override vertex buffer the renderer draws.
- `acacia-cloth-ffi` exports it to C#.

## Layout

| Module | Responsibility |
|---|---|
| `cloth_data` | `Cloth` and its accessors, `ClothConfigError`, `ClothParticle`, `DistanceConstraint`, `BendConstraint`, `ClothSkinningCoefficient`, and the world-space colliders `CapsuleColliderDef`, `SphereColliderDef` |
| `constraint` | `generate_stretch_constraints`, `generate_bend_constraints`, dihedral measurement |
| `engine` | Pure `check_*` / infallible `apply_*` write helpers for `Cloth`, and `cloth_particles_mut` |
| `generate` | `ClothGeometry`, `vertex_inv_mass`, `clear_generated_geometry`; free of the asset layer |
| `solver` | `simulate`: one fixed step in substeps; `src/solver/bend.rs` holds the dihedral gradients |
| `collision` | `ContactParams`, `vertex_collision_radius`, capsule and sphere contacts with friction |
| `self_collision` | `solve_self_collisions` over a uniform grid keyed at the self-collision distance |
| `collider_sync` | `cloth_collider_sync_system`: places each listed `Collider3D`, warns on a skip |
| `node_descriptor` | `register_cloth_descriptor`; `colliders` saves through `with_entity_ref_list` |
| `simulation_plugin` | `ClothSimulationPlugin`, `cloth_fixed_update_system` |
| `mesh_source` | `resolve_cloth_geometry`, `ClothGeometryCache`, `cloth_geometry_system`; built with `runtime-render` |
| `mesh_output` | `ClothMeshOutput`, `cloth_mesh_output_sync_system`, `cloth_mesh_output_upload_system`; built with `runtime-render` |
| `plugin` | `ClothPlugin`; built with `runtime-render` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `Cloth`: the component, registered under its own name, enableable.
  `mesh` is a bare `AssetId` because the `runtime` tier does not link
  `acacia-mesh`; the descriptor declares it an `AssetRef`, so the node
  loader fetches the mesh with the node. Defaults: stretch stiffness 1, bend stiffness 0,
  gravity on, 10 substeps, every contact feature off.
- `ClothSkinningCoefficient`: per vertex; a `max_distance` of 0 pins the
  vertex, and `collision_sphere_distance` inflates it in contacts.
- `colliders` on `Cloth`: entities whose sphere or capsule `Collider3D`,
  trigger or not, the cloth collides with; authored as node references.
- `ClothGeometry`: what one mesh yields, copied into every cloth using it.

## Flow

1. With `runtime-render`, `cloth_geometry_system` (`EarlyUpdate`)
   regenerates a cloth whose `mesh` differs from the one it was last
   generated from, through `ClothGeometryCache`. A mesh still loading
   leaves the cloth empty until it lands.
2. `cloth_collider_sync_system` (`FixedUpdate`, set `ClothColliderSync`)
   rebuilds each cloth's world-space colliders from the entities it
   lists, keeping last tick's set to derive collider velocity.
3. `cloth_fixed_update_system` (set `ClothSolve`, after the sync) runs
   `simulate` with the fixed delta. Each substep integrates gravity,
   external acceleration and damping, solves stretch then bend
   constraints, then self contacts, then capsules and spheres, and
   derives velocity from the position change.
4. With `runtime-render`, `cloth_mesh_output_sync_system` (`PreRender`)
   copies particle positions into `ClothMeshOutput`, and
   `cloth_mesh_output_upload_system` (before `CollectDrawLists`) streams
   changed positions via `SkinnedMeshGpuStore::prepare_position_stream`
   into `MeshVertexOverrideStore`, which `acacia-material` draws from.

## Invariants and decisions

1. Simulation needs no GPU: `runtime` links neither `acacia-gpu` nor
   `acacia-mesh`, so a dedicated server runs `ClothSimulationPlugin` alone
   and keeps whatever particles were authored.
2. `generated_mesh` (only under `runtime-render`) and every collider field
   skip serde, so no entity handle reaches a document; the descriptor saves
   `colliders` as node ids, an id naming no node failing the load. Particle
   and constraint lists are hidden runtime fields defaulting to empty.
3. `vertex_inv_mass` is the one reader of `max_distance`: zero or below
   pins, `NaN` leaves the vertex free. Contacts and the solver never move
   a particle with inverse mass 0.
4. A zero, negative or `NaN` collision radius, friction or self-collision
   distance turns that feature off rather than moving particles, and the
   self-collision pass allocates nothing until a distance is authored.
5. The collider rebuild is total each tick: a removed reference, or an
   entity despawned, inactive, without an enabled `Collider3D` or of another
   shape, drops out next tick, with one `tracing` warning when a skip starts.
   No `WorldTransform3D` places a collider at its offset, and a non-uniform
   scale grows the radius by the largest axis.
6. After contact, a particle's velocity along the normal is clamped to
   the collider's own, so a moving collider imparts only its own speed
   and a deep static overlap imparts none, at any substep count.
7. `ClothGeometryCache` builds each mesh once; a mesh with no vertices
   or a bad index list yields no geometry.
8. A disabled cloth, or one on an inactive entity, keeps its GPU buffer
   but uploads nothing and drops its mesh override; a removed cloth's
   buffer is released.
9. Constraints come in the order their edge first appears in the index
   list: the Gauss-Seidel solve depends on it, never on hash order.

## Dependencies

- Always `glam`, `hashbrown`, `serde`. `runtime`: `acacia-core`, `acacia-ecs`
  (`dimension-3d`), `acacia-app`, `acacia-node`, `acacia-api-desc`, `acacia-physics3d`, `thiserror`,
  `tracing`. `runtime-render`: `acacia-gpu`, `acacia-loader`, `acacia-mesh`, `acacia-render3d`.
- The package requires `acacia-rendering3d` and `acacia-physics3d` in `packages.toml`.
- Dependents: `acacia` (re-exported as `cloth`) and `acacia-runtime`,
  both under the name `acacia-cloth-runtime`; `acacia-editor-manifest`,
  `acacia-build`, `acacia-cloth-ffi`.

## Features

- `runtime`: components, generation from topology, solver, colliders,
  descriptor and `ClothSimulationPlugin`; used by `acacia-build`,
  `acacia-cloth-ffi` and the `internal-server-cloth` feature of
  `acacia-runtime`.
- `runtime-render`: mesh resolution, mesh output and `ClothPlugin`;
  turned on by the `acacia-cloth` feature of `acacia` and
  `acacia-runtime` and by `editor-package-acacia-cloth` of
  `acacia-editor-manifest`.
- `authoring`: forwards to `acacia-api-desc` and `acacia-node`; turned on
  by `editor-package-acacia-cloth`.

## Testing

- `src/tests/` per module: accessors, generation, constraints, solver, bend
  stability and contact velocity across substep counts, collisions and
  friction, self-collision, collider sync, descriptor round trips,
  plugin scheduling, mesh resolution and mesh output.
- `src/tests/authored_ledger/mod.rs`: every authored field carries
  exactly one claim naming the code that reads it.
- Steps: `breadth.acacia-cloth` (`runtime` only), `gpu.cloth-mesh-output`
  (GPU output tests in `acacia-rendering3d-shader-aot` `cloth_output`),
  `isolation.cloth-runtime-build`, and
  `isolation.runtime-server-product-check` with `internal-server-cloth`.

## Entry points

- `ClothPlugin` (`acacia-runtime`, `acacia-editor-manifest`); `ClothSimulationPlugin` under `internal-server-cloth`.
- `register_cloth_descriptor` (`acacia-build`); `engine` write helpers (`acacia-cloth-ffi`);
  `cloth_particles_mut` (the `acacia-render-integration` deform bench and the `cloth_output` GPU tests).
- `script`: re-exports `Cloth`, `ClothConfigError` and `ClothSkinningCoefficient` under `runtime`.
