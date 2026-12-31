use acacia_core::AssetState;
use acacia_ecs::World;

use super::{
    check_known_shape, check_node, check_shape_index, check_weight, clear_scripted_weights, find_shape, load_state,
    scripted_weight, shape_count, shape_name, unready_error, write_scripted_weight,
};
use crate::blend_shapes::BlendShapeError;
use crate::engine::morph_target_data_new;
use crate::morph::{MorphTarget, MorphTargetData, ScriptedMorphWeights};

fn targets(names: &[&str]) -> MorphTargetData {
    let targets = names
        .iter()
        .map(|name| MorphTarget {
            name: (*name).to_owned(),
            default_weight: 0.0,
            position_deltas: vec![[0.0; 3]],
            normal_deltas: vec![[0.0; 3]],
        })
        .collect();
    morph_target_data_new(1, targets)
}

#[test]
fn a_node_needs_life_a_renderer_and_targets_in_that_order() {
    assert_eq!(check_node(true, true, true), Ok(()));
    assert_eq!(check_node(false, true, true), Err(BlendShapeError::DeadNode));
    assert_eq!(check_node(false, false, false), Err(BlendShapeError::DeadNode));
    assert_eq!(check_node(true, false, true), Err(BlendShapeError::MissingRenderer));
    assert_eq!(check_node(true, false, false), Err(BlendShapeError::MissingRenderer));
    assert_eq!(check_node(true, true, false), Err(BlendShapeError::MissingTargets));
}

#[test]
fn an_unassigned_reference_reads_as_missing_and_an_assigned_one_as_its_state() {
    for state in [
        AssetState::NotLoaded,
        AssetState::Loading,
        AssetState::Loaded,
        AssetState::Failed,
        AssetState::Missing,
    ] {
        assert_eq!(load_state(true, state), state);
        assert_eq!(load_state(false, state), AssetState::Missing);
        assert_eq!(unready_error(false, state), BlendShapeError::UnassignedTargets);
    }
}

#[test]
fn an_asset_without_a_payload_says_why() {
    assert_eq!(
        unready_error(true, AssetState::NotLoaded),
        BlendShapeError::TargetsLoading
    );
    assert_eq!(
        unready_error(true, AssetState::Loading),
        BlendShapeError::TargetsLoading
    );
    assert_eq!(
        unready_error(true, AssetState::Failed),
        BlendShapeError::TargetsUnreadable
    );
    assert_eq!(
        unready_error(true, AssetState::Missing),
        BlendShapeError::UncatalogedTargets
    );
    assert_eq!(
        unready_error(true, AssetState::Loaded),
        BlendShapeError::TargetsWithoutData
    );
}

#[test]
fn a_weight_is_a_number_from_zero_to_one() {
    for weight in [0.0, 0.25, 1.0] {
        assert_eq!(check_weight(weight), Ok(weight));
    }
    for weight in [-0.001, 1.001, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(check_weight(weight), Err(BlendShapeError::WeightOutOfRange), "{weight}");
    }
}

#[test]
fn a_name_is_checked_only_against_a_loaded_asset() {
    let loaded = targets(&["smile", "blink"]);
    assert_eq!(check_known_shape(None, "anything"), Ok(()));
    assert_eq!(check_known_shape(Some(&loaded), "blink"), Ok(()));
    assert_eq!(
        check_known_shape(Some(&loaded), "blin"),
        Err(BlendShapeError::UnknownShape)
    );
    assert_eq!(check_known_shape(Some(&loaded), ""), Err(BlendShapeError::UnknownShape));
}

#[test]
fn shapes_are_counted_named_and_found_in_target_order() {
    let loaded = targets(&["smile", "blink", "frown"]);
    assert_eq!(shape_count(&loaded), 3);
    assert_eq!(shape_count(&targets(&[])), 0);
    assert_eq!(shape_name(&loaded, 0), Some("smile"));
    assert_eq!(shape_name(&loaded, 2), Some("frown"));
    assert_eq!(shape_name(&loaded, 3), None);
    assert_eq!(find_shape(&loaded, "smile"), Some(0));
    assert_eq!(find_shape(&loaded, "frown"), Some(2));
    assert_eq!(find_shape(&loaded, "Frown"), None);
    assert_eq!(check_shape_index(&loaded, 1), Ok("blink"));
    assert_eq!(check_shape_index(&loaded, 3), Err(BlendShapeError::IndexOutOfRange));
    assert_eq!(
        check_shape_index(&loaded, u32::MAX),
        Err(BlendShapeError::IndexOutOfRange)
    );
}

#[test]
fn the_scripted_layer_is_added_by_its_first_weight_and_keeps_a_zero() {
    let mut world = World::new();
    world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
    let node = world.spawn();
    assert_eq!(
        scripted_weight(world.get_component::<ScriptedMorphWeights>(node).as_deref(), "smile"),
        0.0
    );

    write_scripted_weight(&mut world, node, "smile", 0.5);
    write_scripted_weight(&mut world, node, "blink", 1.0);
    write_scripted_weight(&mut world, node, "smile", 0.0);

    {
        let weights = world.get_component::<ScriptedMorphWeights>(node);
        assert_eq!(
            weights.as_deref().map(|weights| weights.weights.clone()),
            Some(vec![("smile".to_owned(), 0.0), ("blink".to_owned(), 1.0)])
        );
        assert_eq!(scripted_weight(weights.as_deref(), "blink"), 1.0);
        assert_eq!(scripted_weight(weights.as_deref(), "frown"), 0.0);
    }

    let mut weights = world
        .get_component_mut::<ScriptedMorphWeights>(node)
        .expect("the first weight added the layer");
    clear_scripted_weights(&mut weights);
    assert!(weights.is_empty());
}

#[test]
fn a_dead_node_takes_no_weight() {
    let mut world = World::new();
    world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
    let node = world.spawn();
    world.despawn(node);

    write_scripted_weight(&mut world, node, "smile", 0.5);

    assert!(world.get_component::<ScriptedMorphWeights>(node).is_none());
}

#[test]
fn each_refusal_says_its_rule() {
    assert_eq!(BlendShapeError::DeadNode.to_string(), "entity is not alive");
    assert_eq!(
        BlendShapeError::MissingRenderer.to_string(),
        "entity has no SkinnedMeshRenderer"
    );
    assert_eq!(
        BlendShapeError::TargetsLoading.to_string(),
        "blend shape target asset is still loading; retry on a later frame"
    );
    assert_eq!(
        BlendShapeError::WeightOutOfRange.to_string(),
        "blend shape weight must be finite and in [0, 1]"
    );
    assert_eq!(
        BlendShapeError::IndexOutOfRange.to_string(),
        "blend shape index is out of range"
    );
}
