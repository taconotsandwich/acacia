//! Resolving a cloth's authored mesh into [`ClothGeometry`].
//!
//! This is the only part of the authoring path that touches the asset layer, so
//! it is the only part that needs acacia-mesh (and therefore acacia-gpu); the
//! derivation itself lives in [`crate::generate`]. A cloth whose mesh has not
//! arrived yet resolves to nothing and stays empty: the solver iterates an empty
//! particle list, which costs nothing and cannot panic, and the next frame after
//! the asset lands the cloth is populated.
//!
//! The per-mesh cache mirrors `MeshSampleDataCache` in acacia-vfx: the edge
//! deduplication and dihedral-angle pass runs once per unique mesh, and every
//! cloth referencing it copies the result.

use acacia_core::AssetId;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::Resource;
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::Mesh;
use std::collections::hash_map::Entry;
use std::collections::HashMap;

use crate::cloth_data::ClothData;
use crate::generate::{clear_generated_geometry, ClothGeometry};

/// Resolve `mesh_id` through the server and build the cloth geometry for it.
///
/// `None` while the id is nil, unknown, or still loading, and for a mesh with no
/// usable triangles. Mirrors `acacia_vfx::shape::resolve_mesh_sample_data`:
/// prefer an existing handle, else start a load that resolves on a later frame.
pub fn resolve_cloth_geometry(server: &AssetServer, mesh_id: AssetId) -> Option<ClothGeometry> {
    if mesh_id == AssetId::NIL {
        return None;
    }
    let handle = server.get_handle::<Mesh>(mesh_id).or_else(|| {
        server
            .has_catalog_entry(mesh_id)
            .then(|| server.load::<Mesh>(mesh_id))
    })?;
    if handle.state() != HandleState::Loaded {
        return None;
    }
    let mesh = handle.get()?;
    ClothGeometry::from_topology(&mesh.positions, &mesh.indices)
}

/// Per-mesh cache of built [`ClothGeometry`], keyed by mesh [`AssetId`].
///
/// A mesh that has not resolved yet is not cached, so a cloth keeps asking until
/// the asset lands.
#[derive(Debug, Default)]
pub struct ClothGeometryCache {
    entries: HashMap<AssetId, ClothGeometry>,
}

impl Resource for ClothGeometryCache {}

impl ClothGeometryCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cached geometry for `mesh_id`, resolving and building it on a miss.
    pub fn get_or_build(
        &mut self,
        server: &AssetServer,
        mesh_id: AssetId,
    ) -> Option<&ClothGeometry> {
        if let Entry::Vacant(entry) = self.entries.entry(mesh_id) {
            entry.insert(resolve_cloth_geometry(server, mesh_id)?);
        }
        self.entries.get(&mesh_id)
    }

    /// Number of distinct meshes with cached geometry.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a mesh id already has cached geometry.
    pub fn contains(&self, mesh_id: AssetId) -> bool {
        self.entries.contains_key(&mesh_id)
    }
}

/// Generate particles and constraints for every cloth whose authored mesh has
/// changed since it was last generated.
///
/// Runs ahead of the fixed-update solver, and does nothing at all for a cloth
/// that is already up to date, so a populated cloth costs one id comparison per
/// frame.
pub fn cloth_geometry_system(
    mut cloths: Query<'_, &'static mut ClothData>,
    server: Option<Res<'_, AssetServer>>,
    cache: Option<ResMut<'_, ClothGeometryCache>>,
) {
    let (Some(server), Some(mut cache)) = (server, cache) else {
        return;
    };

    cloths.each_mut(|cloth| {
        if cloth.mesh == cloth.generated_mesh {
            return;
        }
        if cloth.mesh == AssetId::NIL {
            clear_generated_geometry(cloth);
            cloth.generated_mesh = AssetId::NIL;
            return;
        }
        let Some(geometry) = cache.get_or_build(&server, cloth.mesh) else {
            return;
        };
        geometry.apply_to(cloth);
        cloth.generated_mesh = cloth.mesh;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_ecs::FixedTimestep;
    use acacia_mesh::{encode_mesh, BoundingBox, MeshLoader, VertexFormat};
    use glam::Vec3;

    use crate::cloth_data::ClothSkinningCoefficient;
    use crate::plugin::ClothPlugin;

    /// A unit quad in the XY plane: four vertices, five unique edges, one
    /// interior edge shared by the two triangles.
    fn quad_mesh() -> Mesh {
        Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 2, 1, 3, 2],
            bounds: BoundingBox {
                min: [0.0, -1.0, 0.0],
                max: [1.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormal,
            lods: Vec::new(),
        }
    }

    fn load_mesh(app: &mut App, id: AssetId, mesh: &Mesh) {
        let bytes = encode_mesh(mesh);
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        let handle = server.load_from_bytes::<Mesh>(id, &bytes);
        assert_eq!(
            handle.state(),
            HandleState::Loaded,
            "the test mesh must load synchronously"
        );
    }

    fn cloth_app() -> App {
        let mut app = App::new();
        app.add_plugin(ClothPlugin);
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        app.add_resource(FixedTimestep {
            fixed_delta_secs: 1.0 / 60.0,
            delta_secs: 1.0 / 60.0,
            ..FixedTimestep::new()
        });
        app
    }

    #[test]
    fn an_authored_mesh_becomes_particles_and_constraints() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();
        load_mesh(&mut app, mesh_id, &quad_mesh());

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                mesh: mesh_id,
                use_gravity: false,
                ..Default::default()
            },
        );

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert_eq!(cloth.particles.len(), 4);
        assert_eq!(cloth.stretch_constraints.len(), 5);
        assert_eq!(cloth.bend_constraints.len(), 1);
        assert_eq!(cloth.generated_mesh, mesh_id);
    }

    #[test]
    fn the_solver_moves_generated_particles_under_gravity() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();
        load_mesh(&mut app, mesh_id, &quad_mesh());

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                mesh: mesh_id,
                solver_frequency: 1,
                use_gravity: true,
                gravity: Vec3::new(0.0, -9.81, 0.0),
                ..Default::default()
            },
        );

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert_eq!(cloth.particles.len(), 4);
        // Rest positions sit at y = 0 and y = -1; one solved tick must have
        // moved every one of them down, which only happens if generation ran
        // ahead of the fixed-update solver in the same frame.
        assert!(cloth.particles[0].position.y < 0.0);
        assert!(cloth.particles[2].position.y < -1.0);
        assert!(cloth
            .particles
            .iter()
            .all(|particle| particle.velocity.y < 0.0));
    }

    #[test]
    fn authored_pins_hold_a_generated_cloth_up() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();
        load_mesh(&mut app, mesh_id, &quad_mesh());

        // Same mesh, same gravity; only the authored coefficients differ.
        let hung = app.world.spawn();
        app.world.insert(
            hung,
            ClothData {
                mesh: mesh_id,
                solver_frequency: 4,
                use_gravity: true,
                gravity: Vec3::new(0.0, -9.81, 0.0),
                coefficients: vec![
                    ClothSkinningCoefficient::default(),
                    ClothSkinningCoefficient::default(),
                ],
                ..Default::default()
            },
        );
        let loose = app.world.spawn();
        app.world.insert(
            loose,
            ClothData {
                mesh: mesh_id,
                solver_frequency: 4,
                use_gravity: true,
                gravity: Vec3::new(0.0, -9.81, 0.0),
                ..Default::default()
            },
        );

        for _ in 0..60 {
            app.update();
        }

        let hung = app.world.get::<ClothData>(hung).unwrap();
        assert_eq!(hung.particles[0].position, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(hung.particles[1].position, Vec3::new(1.0, 0.0, 0.0));
        assert!(
            hung.particles[2].position.y > -1.5,
            "the unpinned edge must hang from the pins, y = {}",
            hung.particles[2].position.y
        );

        let loose = app.world.get::<ClothData>(loose).unwrap();
        assert!(
            loose.particles[0].position.y < -3.0,
            "an unpinned cloth falls off the world, y = {}",
            loose.particles[0].position.y
        );
    }

    #[test]
    fn a_cloth_stays_empty_until_its_mesh_arrives() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                mesh: mesh_id,
                use_gravity: true,
                ..Default::default()
            },
        );

        // The mesh is unknown to the server: several frames of solving an empty
        // cloth must be inert rather than a panic or a half-built state.
        for _ in 0..3 {
            app.update();
        }
        {
            let cloth = app.world.get::<ClothData>(entity).unwrap();
            assert!(cloth.particles.is_empty());
            assert!(cloth.stretch_constraints.is_empty());
            assert_eq!(cloth.generated_mesh, AssetId::NIL);
        }
        assert!(app.world.resource::<ClothGeometryCache>().is_empty());

        load_mesh(&mut app, mesh_id, &quad_mesh());
        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert_eq!(cloth.particles.len(), 4);
        assert_eq!(cloth.stretch_constraints.len(), 5);
        assert_eq!(cloth.generated_mesh, mesh_id);
    }

    #[test]
    fn geometry_is_built_once_per_mesh_and_reused() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();
        load_mesh(&mut app, mesh_id, &quad_mesh());

        for _ in 0..3 {
            let entity = app.world.spawn();
            app.world.insert(
                entity,
                ClothData {
                    mesh: mesh_id,
                    use_gravity: false,
                    ..Default::default()
                },
            );
        }

        app.update();
        app.update();

        let cache = app.world.resource::<ClothGeometryCache>();
        assert_eq!(cache.len(), 1, "one mesh must build one cache entry");
        assert!(cache.contains(mesh_id));
    }

    #[test]
    fn clearing_the_mesh_reference_drops_the_derived_geometry() {
        let mut app = cloth_app();
        let mesh_id = AssetId::new();
        load_mesh(&mut app, mesh_id, &quad_mesh());

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                mesh: mesh_id,
                use_gravity: false,
                ..Default::default()
            },
        );
        app.update();
        assert_eq!(
            app.world.get::<ClothData>(entity).unwrap().particles.len(),
            4
        );

        app.world.get_mut::<ClothData>(entity).unwrap().mesh = AssetId::NIL;
        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert!(cloth.particles.is_empty());
        assert!(cloth.bend_constraints.is_empty());
        assert_eq!(cloth.generated_mesh, AssetId::NIL);
    }

    #[test]
    fn a_cloth_without_a_mesh_keeps_its_authored_particles() {
        let mut app = cloth_app();

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                use_gravity: false,
                particles: vec![crate::cloth_data::ClothParticle::new(
                    Vec3::new(3.0, 4.0, 5.0),
                    1.0,
                )],
                ..Default::default()
            },
        );

        app.update();

        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert_eq!(cloth.particles.len(), 1);
        assert_eq!(cloth.particles[0].position, Vec3::new(3.0, 4.0, 5.0));
    }
}
