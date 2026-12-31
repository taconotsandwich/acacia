//! The scripted layer the plugin requires beside a morph target reference, up
//! to the weights the renderer draws.

use acacia_ecs::{Entity, FrameExecution};
use acacia_render3d::{MeshFilter, SkinnedMeshRenderer};

use super::deformation_bounds::loaded;
use super::*;
use crate::morph::{MorphTarget, MorphTargetData, MorphTargetRef, MorphWeights, ScriptedMorphWeights};

/// A skinned mesh with the blend shape `smile`, which animation holds at
/// `animated`.
fn spawn_smiling(app: &mut App, animated: f32) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, MeshFilter::default());
    app.world.insert(entity, SkinnedMeshRenderer::default());
    app.world.insert(
        entity,
        MorphWeights {
            weights: vec![("smile".into(), animated)],
        },
    );
    app.world.insert(
        entity,
        MorphTargetRef {
            morphs: loaded(MorphTargetData {
                vertex_count: 1,
                targets: vec![MorphTarget {
                    name: "smile".into(),
                    default_weight: 0.0,
                    position_deltas: vec![[1.0, 0.0, 0.0]],
                    normal_deltas: Vec::new(),
                }],
            }),
        },
    );
    entity
}

/// The weights the renderer of `entity` draws after one rendered frame.
fn drawn_weights(app: &mut App, entity: Entity) -> Vec<f32> {
    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    let renderer = app.world.get_component::<SkinnedMeshRenderer>(entity).unwrap();
    acacia_render3d::engine::skinned_mesh_morph_weights(&renderer)
        .iter()
        .map(|weight| weight.weight)
        .collect()
}

#[test]
fn the_engine_adds_and_keeps_the_scripted_layer_of_every_morph_target_reference() {
    let mut app = make_app();
    let entity = spawn_smiling(&mut app, 0.0);

    assert!(
        app.world
            .get_component::<ScriptedMorphWeights>(entity)
            .unwrap()
            .is_empty()
    );
    assert!(!app.world.remove_component::<ScriptedMorphWeights>(entity));
    assert!(app.world.get_component::<ScriptedMorphWeights>(entity).is_some());
}

#[test]
fn a_first_scripted_weight_draws_in_the_next_rendered_frame_and_a_clear_gives_the_node_back() {
    let mut app = make_app();
    let entity = spawn_smiling(&mut app, 1.0);
    let script = |app: &mut App, write: &dyn Fn(&mut ScriptedMorphWeights)| {
        write(&mut app.world.get_component_mut::<ScriptedMorphWeights>(entity).unwrap());
    };

    script(&mut app, &|weights| weights.set_weight("smile", 0.25));
    assert_eq!(drawn_weights(&mut app, entity), [0.25]);

    script(&mut app, &|weights| weights.set_weight("smile", 0.0));
    assert_eq!(drawn_weights(&mut app, entity), [0.0; 0]);

    script(&mut app, &|weights| {
        crate::engine::blend_shapes::clear_scripted_weights(weights)
    });
    assert_eq!(drawn_weights(&mut app, entity), [1.0]);
}
