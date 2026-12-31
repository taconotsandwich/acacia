use acacia_animation_core::engine::{
    animation_bool_named, animation_float_named, animation_int_named, animation_parameters_floats,
    animation_trigger_named, parameter_layout_bool_names_mut, parameter_layout_float_names_mut,
    parameter_layout_int_names_mut, parameter_layout_trigger_names_mut, parameter_layout_vec3_names_mut,
};
use acacia_animation_core::{AnimationParameterName, ParameterLayout};
use glam::Vec3;

use crate::components::{Animator3D, AnimatorParameterLayout};
use crate::engine;
use crate::graph::node::AnimationGraph3D;
use crate::graph::parameter::AnimationVector3;
use acacia_core::AssetId;
use std::sync::Arc;

fn name(text: &str) -> AnimationParameterName {
    AnimationParameterName::new(text)
}

/// Two parameters of every kind, in an order that is not the order of their
/// names, and one name, `shared`, that a float and an int both carry.
fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 1);
    parameter_layout_float_names_mut(&mut layout).insert("lean".into(), 0);
    parameter_layout_float_names_mut(&mut layout).insert("shared".into(), 2);
    parameter_layout_bool_names_mut(&mut layout).insert("grounded".into(), 1);
    parameter_layout_bool_names_mut(&mut layout).insert("armed".into(), 0);
    parameter_layout_int_names_mut(&mut layout).insert("combo".into(), 1);
    parameter_layout_int_names_mut(&mut layout).insert("shared".into(), 0);
    parameter_layout_trigger_names_mut(&mut layout).insert("jump".into(), 1);
    parameter_layout_trigger_names_mut(&mut layout).insert("attack".into(), 0);
    parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 1);
    parameter_layout_vec3_names_mut(&mut layout).insert("look".into(), 0);
    layout
}

#[test]
fn an_interned_name_finds_the_index_its_kind_gives_it() {
    let indexed = AnimatorParameterLayout::new(layout());

    assert_eq!(indexed.float_index(name("speed")), Some(1));
    assert_eq!(indexed.float_index(name("lean")), Some(0));
    assert_eq!(indexed.float_index(name("shared")), Some(2));
    assert_eq!(indexed.bool_index(name("grounded")), Some(1));
    assert_eq!(indexed.bool_index(name("armed")), Some(0));
    assert_eq!(indexed.int_index(name("combo")), Some(1));
    assert_eq!(indexed.int_index(name("shared")), Some(0));
    assert_eq!(indexed.trigger_index(name("jump")), Some(1));
    assert_eq!(indexed.trigger_index(name("attack")), Some(0));
    assert_eq!(indexed.vec3_index(name("aim")), Some(1));
    assert_eq!(indexed.vec3_index(name("look")), Some(0));
    assert_eq!(indexed, layout());
}

#[test]
fn a_name_of_another_kind_or_of_no_parameter_finds_nothing() {
    let indexed = AnimatorParameterLayout::new(layout());

    assert_eq!(indexed.float_index(name("armed")), None);
    assert_eq!(indexed.bool_index(name("speed")), None);
    assert_eq!(indexed.int_index(name("jump")), None);
    assert_eq!(indexed.trigger_index(name("aim")), None);
    assert_eq!(indexed.vec3_index(name("combo")), None);
    assert_eq!(indexed.float_index(name("a name no graph declares")), None);
    assert_eq!(indexed.float_index(AnimationParameterName::from_raw(0)), None);
    assert_eq!(indexed.float_index(AnimationParameterName::from_raw(u32::MAX)), None);

    let empty = AnimatorParameterLayout::default();
    assert_eq!(empty.float_index(name("speed")), None);
    assert_eq!(empty.vec3_index(name("aim")), None);
    assert_ne!(empty, layout());
}

#[test]
fn handles_write_and_read_the_slots_their_names_have_in_the_animator_graph() {
    let mut animator = Animator3D::new(AssetId::NIL, 4, &layout());

    assert!(animator.set_float(&animation_float_named("speed"), 3.5));
    assert!(animator.set_float(&animation_float_named("shared"), -1.0));
    assert!(animator.set_int(&animation_int_named("shared"), 9));
    assert!(animator.set_bool(&animation_bool_named("grounded"), true));
    assert!(animator.set_vector3(&AnimationVector3::named("aim"), Vec3::new(1.0, 2.0, 3.0)));
    assert!(animator.trigger(&animation_trigger_named("jump")));

    assert_eq!(animation_parameters_floats(&animator.parameters), [0.0, 3.5, -1.0]);
    assert_eq!(animator.parameters.int(0), 9);
    assert_eq!(animator.parameters.int(1), 0);
    assert_eq!(animator.parameters.vec3(1), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(animator.parameters.vec3(0), Vec3::ZERO);
    assert!(animator.parameters.trigger(1));
    assert!(!animator.parameters.trigger(0));

    assert_eq!(animator.get_float(&animation_float_named("speed")), Some(3.5));
    assert_eq!(animator.get_float(&animation_float_named("lean")), Some(0.0));
    assert_eq!(animator.get_int(&animation_int_named("shared")), Some(9));
    assert_eq!(animator.get_bool(&animation_bool_named("grounded")), Some(true));
    assert_eq!(animator.get_bool(&animation_bool_named("armed")), Some(false));
    assert_eq!(
        animator.get_vector3(&AnimationVector3::named("aim")),
        Some(Vec3::new(1.0, 2.0, 3.0))
    );

    assert!(!animator.set_float(&animation_float_named("armed"), 1.0));
    assert!(!animator.set_bool(&animation_bool_named("speed"), true));
    assert!(!animator.set_int(&animation_int_named("jump"), 1));
    assert!(!animator.trigger(&animation_trigger_named("speed")));
    assert!(!animator.set_vector3(&AnimationVector3::named("speed"), Vec3::ONE));
    assert_eq!(animator.get_float(&animation_float_named("armed")), None);
    assert_eq!(animator.get_vector3(&AnimationVector3::named("speed")), None);
}

#[test]
fn the_engine_checks_and_applies_a_write_by_interned_name() {
    let mut animator = Animator3D::new(AssetId::NIL, 4, &layout());
    let before = animator.parameters.revision();

    let write = engine::check_set_float(&animator, name("speed"), 2.0).expect("speed is a float");
    assert_eq!(write, (name("speed"), 2.0));
    assert_eq!(animator.parameters.revision(), before);
    engine::apply_set_float(&mut animator, write);
    assert_eq!(engine::animator_get_float(&animator, name("speed")), Some(2.0));

    let write = engine::check_set_bool(&animator, name("armed"), true).expect("armed is a bool");
    engine::apply_set_bool(&mut animator, write);
    assert_eq!(engine::animator_get_bool(&animator, name("armed")), Some(true));
    assert_eq!(engine::animator_get_bool(&animator, name("grounded")), Some(false));

    let write = engine::check_set_int(&animator, name("combo"), 6).expect("combo is an int");
    engine::apply_set_int(&mut animator, write);
    assert_eq!(engine::animator_get_int(&animator, name("combo")), Some(6));
    assert_eq!(engine::animator_get_int(&animator, name("shared")), Some(0));

    let write = engine::check_set_vec3(&animator, name("look"), Vec3::X).expect("look is a vector");
    engine::apply_set_vec3(&mut animator, write);
    assert_eq!(engine::animator_get_vec3(&animator, name("look")), Some(Vec3::X));
    assert_eq!(engine::animator_get_vec3(&animator, name("aim")), Some(Vec3::ZERO));

    let write = engine::check_set_trigger(&animator, name("attack")).expect("attack is a trigger");
    engine::apply_set_trigger(&mut animator, write);
    assert!(animator.parameters.trigger(0));
    assert!(!animator.parameters.trigger(1));

    assert_eq!(
        engine::check_set_float(&animator, name("armed"), 1.0),
        Err("unknown float parameter")
    );
    assert_eq!(
        engine::check_set_float(&animator, name("speed"), f32::NAN),
        Err("float parameter must be finite")
    );
    assert_eq!(
        engine::check_set_bool(&animator, name("speed"), true),
        Err("unknown bool parameter")
    );
    assert_eq!(
        engine::check_set_int(&animator, name("speed"), 1),
        Err("unknown int parameter")
    );
    assert_eq!(
        engine::check_set_trigger(&animator, name("speed")),
        Err("unknown trigger parameter")
    );
    assert_eq!(
        engine::check_set_vec3(&animator, name("speed"), Vec3::ONE),
        Err("unknown vec3 parameter")
    );
    assert_eq!(
        engine::check_set_vec3(&animator, name("aim"), Vec3::new(f32::INFINITY, 0.0, 0.0)),
        Err("vec3 parameter must be finite")
    );
    assert_eq!(engine::animator_get_float(&animator, name("armed")), None);
    assert_eq!(engine::animator_get_bool(&animator, name("speed")), None);
    assert_eq!(engine::animator_get_int(&animator, name("speed")), None);
    assert_eq!(engine::animator_get_vec3(&animator, name("speed")), None);
}

#[test]
fn a_write_checked_against_one_graph_is_dropped_when_the_graph_no_longer_has_the_name() {
    let animator = Animator3D::new(AssetId::NIL, 4, &layout());
    let speed = engine::check_set_float(&animator, name("speed"), 2.0).expect("speed is a float");
    let armed = engine::check_set_bool(&animator, name("armed"), true).expect("armed is a bool");
    let combo = engine::check_set_int(&animator, name("combo"), 6).expect("combo is an int");
    let look = engine::check_set_vec3(&animator, name("look"), Vec3::X).expect("look is a vector");
    let attack = engine::check_set_trigger(&animator, name("attack")).expect("attack is a trigger");

    let mut animator = Animator3D::new(AssetId::NIL, 4, &ParameterLayout::default());
    let before = animator.parameters.revision();
    engine::apply_set_float(&mut animator, speed);
    engine::apply_set_bool(&mut animator, armed);
    engine::apply_set_int(&mut animator, combo);
    engine::apply_set_vec3(&mut animator, look);
    engine::apply_set_trigger(&mut animator, attack);
    assert_eq!(animator.parameters.revision(), before);
}

#[test]
fn a_reloaded_graph_moves_each_name_to_its_new_slot() {
    let mut animator = Animator3D::new(AssetId::NIL, 4, &layout());
    assert!(animator.set_float(&animation_float_named("speed"), 3.5));

    let mut reloaded = ParameterLayout::default();
    parameter_layout_float_names_mut(&mut reloaded).insert("weight".into(), 0);
    parameter_layout_float_names_mut(&mut reloaded).insert("lean".into(), 1);
    parameter_layout_float_names_mut(&mut reloaded).insert("speed".into(), 2);
    parameter_layout_bool_names_mut(&mut reloaded).insert("shared".into(), 0);
    let graph = Arc::new(AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: reloaded.clone(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 16,
        state_metadata: Vec::new(),
    });
    animator.sync_to_graph(&graph);

    assert_eq!(animator.parameter_layout, reloaded);
    assert_eq!(animator.get_float(&animation_float_named("speed")), Some(3.5));
    assert!(animator.set_float(&animation_float_named("speed"), 5.0));
    assert!(animator.set_float(&animation_float_named("weight"), 0.25));
    assert_eq!(animation_parameters_floats(&animator.parameters), [0.25, 0.0, 5.0]);
    assert!(animator.set_bool(&animation_bool_named("shared"), true));
    assert!(!animator.set_float(&animation_float_named("shared"), 1.0));
    assert!(!animator.set_int(&animation_int_named("shared"), 1));
    assert!(!animator.set_bool(&animation_bool_named("grounded"), true));
    assert!(!animator.trigger(&animation_trigger_named("jump")));
    assert_eq!(animator.get_vector3(&AnimationVector3::named("aim")), None);
}

#[test]
fn a_vector_handle_carries_the_interned_name_of_its_parameter() {
    let aim = AnimationVector3::named("aim");

    assert_eq!(aim.interned(), name("aim"));
    assert_ne!(AnimationVector3::named("look").interned(), name("aim"));
    assert_eq!(aim.name(), "aim");
}
