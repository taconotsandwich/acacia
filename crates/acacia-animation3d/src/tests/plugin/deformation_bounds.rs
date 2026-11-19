use super::*;
use crate::morph::{MorphTarget, MorphTargetData, MorphTargetRef, MorphWeights};
use acacia_ecs::{FrameExecution, Phase};
use acacia_loader::Handle;
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render3d::{Camera3D, MeshFilter3D, SkinnedMeshRenderer3D, VisibilityBitset3D};

fn loaded<T: acacia_core::Asset + acacia_core::Resource>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(value));
    handle
}

#[test]
fn scheduled_morph_sync_precedes_visibility_even_when_culling_is_registered_first() {
    let mut app = App::new();
    app.add_resource(VisibilityBitset3D::new());
    app.schedule.add_system_to_set(
        Phase::PreRender,
        "FrustumCull",
        acacia_render3d::frustum_cull_system,
    );
    app.add_plugin(AnimationPlugin3D);
    let camera = app.world.spawn();
    app.world.insert(camera, Camera3D::default());
    app.world.insert(camera, GlobalTransform3D::identity());
    let mesh = loaded(Mesh {
        vertex_format: VertexFormat::Position,
        positions: vec![[0.0; 3]; 3],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        lods: Vec::new(),
        bounds: BoundingBox {
            min: [-1.0; 3],
            max: [1.0; 3],
        },
    });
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
    app.world.insert(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.insert(entity, SkinnedMeshRenderer3D::default());
    app.world.insert(entity, MorphTargetRef { morphs });
    app.world.insert(
        entity,
        MorphWeights {
            weights: vec![("shift".into(), 1.0)],
        },
    );
    app.world.insert(
        entity,
        GlobalTransform3D {
            position: Vec3::new(100.0, 0.0, 5.0),
            ..GlobalTransform3D::identity()
        },
    );
    app.schedule
        .run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert!(
        app.world
            .resource::<VisibilityBitset3D>()
            .test(entity.index())
    );
    app.world
        .get_component_mut::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clear();
    app.schedule
        .run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert!(
        !app.world
            .resource::<VisibilityBitset3D>()
            .test(entity.index())
    );
}
