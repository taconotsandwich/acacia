use super::*;

#[test]
fn mesh_on_animator_consumes_interpolated_skinning_and_morphs() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    let skeleton_id = app.world.get::<SkeletonRef>(entity).unwrap().skeleton.id();
    app.world.insert(
        entity,
        SkinRef {
            skin: loaded(Skin {
                skeleton_id,
                influences: vec![acacia_core::SkinInfluence::default()],
                bind_correction: Vec::new(),
            }),
        },
    );
    app.world.insert(
        entity,
        MorphTargetRef {
            morphs: loaded(MorphTargetData {
                vertex_count: 1,
                targets: vec![crate::MorphTarget {
                    name: "shape".into(),
                    default_weight: 0.0,
                    position_deltas: vec![[1.0, 0.0, 0.0]],
                    normal_deltas: vec![[0.0; 3]],
                }],
            }),
        },
    );
    app.world.insert(
        entity,
        MeshFilter3D {
            mesh: Handle::new(AssetId::NIL),
            lod_meshes: Vec::new(),
        },
    );
    app.world.insert(entity, SkinnedMeshRenderer3D::default());
    tick(&mut app, 0.25, FrameExecution::UpdateAndRender);
    let renderer = app.world.get::<SkinnedMeshRenderer3D>(entity).unwrap();
    close(renderer.skin_matrices()[0].w_axis.x, 0.15);
    let targets = renderer.morph_targets().expect("morph targets synced");
    let [weight] = renderer.morph_weights() else {
        panic!("one active morph target expected");
    };
    close(
        weight.weight * targets.target(weight.target as usize).positions[0][0],
        0.15,
    );
    close(app.world.get::<SkinningData>(entity).unwrap().matrices[0].w_axis.x, 0.2);
    close(app.world.get::<MorphWeights>(entity).unwrap().weights[0].1, 0.2);
    close(cursor(&app, entity), 0.2);
}
