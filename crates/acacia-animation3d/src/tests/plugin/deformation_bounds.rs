use super::*;
use crate::morph::{MorphTarget, MorphTargetData, MorphTargetRef, MorphWeights};
use acacia_core::engine::EntityBits;
use acacia_core::{Aabb3D, Vector3};
use acacia_ecs::{FrameExecution, Phase};
use acacia_loader::Handle;
use acacia_mesh::MeshVertexAttributes;
use acacia_render3d::{Camera3D, SkinnedMeshRenderer, VisibilityBitset3D};

pub(super) fn loaded<T: acacia_core::Asset + acacia_core::Resource>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

#[test]
fn scheduled_morph_sync_precedes_visibility_even_when_culling_is_registered_first() {
    let mut app = App::new();
    app.add_resource(VisibilityBitset3D::new());
    app.schedule
        .add_system_to_set(Phase::PreRender, "FrustumCull", acacia_render3d::frustum_cull_system);
    app.add_plugin(AnimationPlugin3D);
    let camera = app.world.spawn();
    app.world.insert(camera, Camera3D::default());
    app.world.insert(camera, WorldTransform3D::identity());
    let mesh = loaded(acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        vertex_format: MeshVertexAttributes::Position,
        positions: vec![[0.0; 3]; 3],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        lods: Vec::new(),
        bounds: Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0)),
    }));
    let morphs = loaded(MorphTargetData {
        vertex_count: 3,
        targets: vec![MorphTarget {
            name: "shift".into(),
            default_weight: 0.0,
            position_deltas: vec![[-100.0, 0.0, 0.0]; 3],
            normal_deltas: Vec::new(),
        }],
    });
    let entity = app.world.spawn();
    app.world
        .insert(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    app.world.insert(entity, SkinnedMeshRenderer::default());
    app.world.insert(entity, MorphTargetRef { morphs });
    app.world.insert(
        entity,
        MorphWeights {
            weights: vec![("shift".into(), 1.0)],
        },
    );
    app.world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(100.0, 0.0, 5.0))
            .to_world(),
    );
    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert!(app.world.resource::<VisibilityBitset3D>().test(entity.index()));
    app.world
        .get_component_mut::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clear();
    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert!(!app.world.resource::<VisibilityBitset3D>().test(entity.index()));
}
