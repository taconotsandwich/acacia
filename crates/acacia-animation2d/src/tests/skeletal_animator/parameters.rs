//! Parameter writes and reads by interned name on an [`Animator2D`].

use std::sync::Arc;

use acacia_animation_core::engine::{
    animation_bool_named, animation_float_named, animation_int_named, animation_trigger_named,
};
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind, AnimationParameterName,
};
use acacia_core::AssetId;
use acacia_value::Value;

use crate::engine;
use crate::graph::{AnimationGraph2D, AnimationGraph2DDescriptor, AnimationNode2DDescriptor, compile_descriptor_2d};
use crate::skeletal_animator::Animator2D;

fn name(text: &str) -> AnimationParameterName {
    AnimationParameterName::new(text)
}

fn graph(parameters: &[(&str, AnimationParameterKind, Value)]) -> Arc<AnimationGraph2D> {
    let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: parameters
            .iter()
            .zip(1..)
            .map(|((name, kind, default_value), id)| AnimationParameterDescriptor {
                id: AnimationParameterId(id),
                name: (*name).into(),
                kind: *kind,
                default_value: default_value.clone(),
            })
            .collect(),
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    });
    Arc::new(graph.expect("the graph compiles"))
}

/// Two parameters of every kind, one name, `shared`, being both a float and an int.
fn animator() -> Animator2D {
    let float = |value| (AnimationParameterKind::Float, Value::Float(value));
    let bool = |value| (AnimationParameterKind::Bool, Value::Bool(value));
    let int = |value| (AnimationParameterKind::Int, Value::Int(value));
    let trigger = || (AnimationParameterKind::Trigger, Value::Bool(false));
    let declared = [
        ("lean", float(0.5)),
        ("speed", float(1.0)),
        ("armed", bool(false)),
        ("grounded", bool(true)),
        ("shared", int(3)),
        ("combo", int(2)),
        ("attack", trigger()),
        ("jump", trigger()),
    ]
    .map(|(name, (kind, value))| (name, kind, value));
    let mut animator = Animator2D::default();
    animator.sync_to_graph(&graph(&declared));
    animator.pose_dirty = false;
    animator
}

#[test]
fn handles_write_and_read_the_slots_their_names_have_in_the_graph() {
    let mut animator = animator();

    assert!(animator.set_float(&animation_float_named("speed"), 3.5));
    assert!(animator.set_bool(&animation_bool_named("armed"), true));
    assert!(animator.set_int(&animation_int_named("shared"), 9));
    assert!(animator.trigger(&animation_trigger_named("jump")));

    assert_eq!(animator.get_float(&animation_float_named("speed")), Some(3.5));
    assert_eq!(animator.get_float(&animation_float_named("lean")), Some(0.5));
    assert_eq!(animator.get_bool(&animation_bool_named("armed")), Some(true));
    assert_eq!(animator.get_bool(&animation_bool_named("grounded")), Some(true));
    assert_eq!(animator.get_int(&animation_int_named("shared")), Some(9));
    assert_eq!(animator.get_int(&animation_int_named("combo")), Some(2));
    assert!(!animator.parameters.trigger(0));
    assert!(animator.parameters.trigger(1));

    assert!(!animator.set_float(&animation_float_named("armed"), 1.0));
    assert!(!animator.set_bool(&animation_bool_named("speed"), true));
    assert!(!animator.set_int(&animation_int_named("jump"), 1));
    assert!(!animator.trigger(&animation_trigger_named("combo")));
    assert_eq!(animator.get_float(&animation_float_named("shared")), None);
    assert_eq!(animator.get_bool(&animation_bool_named("speed")), None);
    assert_eq!(animator.get_int(&animation_int_named("speed")), None);
}

#[test]
fn the_engine_checks_and_applies_a_write_by_interned_name() {
    let mut animator = animator();

    let write = engine::check_animator_2d_set_float(&animator, name("speed"), 2.0).expect("speed is a float");
    assert_eq!(write, (name("speed"), 2.0));
    assert!(!animator.pose_dirty);
    engine::apply_animator_2d_set_float(&mut animator, write);
    assert!(std::mem::take(&mut animator.pose_dirty));
    assert_eq!(engine::animator_2d_float_named(&animator, name("speed")), Some(2.0));

    let write = engine::check_animator_2d_set_bool(&animator, name("grounded"), false).expect("grounded is a bool");
    engine::apply_animator_2d_set_bool(&mut animator, write);
    assert!(std::mem::take(&mut animator.pose_dirty));
    assert_eq!(engine::animator_2d_bool_named(&animator, name("grounded")), Some(false));

    let write = engine::check_animator_2d_set_int(&animator, name("combo"), 6).expect("combo is an int");
    engine::apply_animator_2d_set_int(&mut animator, write);
    assert!(std::mem::take(&mut animator.pose_dirty));
    assert_eq!(engine::animator_2d_int_named(&animator, name("combo")), Some(6));

    let write = engine::check_animator_2d_set_trigger(&animator, name("attack")).expect("attack is a trigger");
    engine::apply_animator_2d_set_trigger(&mut animator, write);
    assert!(std::mem::take(&mut animator.pose_dirty));
    assert!(animator.parameters.trigger(0));
    assert!(!animator.parameters.trigger(1));

    assert_eq!(
        engine::check_animator_2d_set_float(&animator, name("speed"), f32::NAN),
        Err("float animation parameter value must be finite")
    );
    assert_eq!(
        engine::check_animator_2d_set_float(&animator, name("armed"), 1.0),
        Err("unknown float animation parameter")
    );
    assert_eq!(
        engine::check_animator_2d_set_bool(&animator, name("speed"), true),
        Err("unknown bool animation parameter")
    );
    assert_eq!(
        engine::check_animator_2d_set_int(&animator, name("speed"), 1),
        Err("unknown int animation parameter")
    );
    assert_eq!(
        engine::check_animator_2d_set_trigger(&animator, name("speed")),
        Err("unknown trigger animation parameter")
    );
}

#[test]
fn a_checked_write_is_dropped_when_the_graph_no_longer_has_the_name() {
    let checked = animator();
    let speed = engine::check_animator_2d_set_float(&checked, name("speed"), 2.0).expect("speed is a float");
    let armed = engine::check_animator_2d_set_bool(&checked, name("armed"), true).expect("armed is a bool");
    let combo = engine::check_animator_2d_set_int(&checked, name("combo"), 6).expect("combo is an int");
    let attack = engine::check_animator_2d_set_trigger(&checked, name("attack")).expect("attack is a trigger");

    let mut animator = Animator2D {
        pose_dirty: false,
        ..Default::default()
    };
    let before = animator.parameters.revision();
    engine::apply_animator_2d_set_float(&mut animator, speed);
    engine::apply_animator_2d_set_bool(&mut animator, armed);
    engine::apply_animator_2d_set_int(&mut animator, combo);
    engine::apply_animator_2d_set_trigger(&mut animator, attack);
    assert_eq!(animator.parameters.revision(), before);
    assert!(!animator.pose_dirty);
}

#[test]
fn a_reloaded_graph_moves_each_name_to_its_new_slot() {
    let mut animator = animator();
    assert!(animator.set_float(&animation_float_named("speed"), 3.5));

    animator.sync_to_graph(&graph(&[
        ("speed", AnimationParameterKind::Float, Value::Float(1.0)),
        ("weight", AnimationParameterKind::Float, Value::Float(0.0)),
        ("combo", AnimationParameterKind::Bool, Value::Bool(false)),
    ]));

    assert_eq!(animator.get_float(&animation_float_named("speed")), Some(3.5));
    assert!(animator.set_float(&animation_float_named("weight"), 0.25));
    assert_eq!(animator.parameters.float(0), 3.5);
    assert_eq!(animator.parameters.float(1), 0.25);
    assert!(animator.set_bool(&animation_bool_named("combo"), true));
    assert!(!animator.set_int(&animation_int_named("combo"), 1));
    assert!(!animator.set_float(&animation_float_named("lean"), 1.0));
}
