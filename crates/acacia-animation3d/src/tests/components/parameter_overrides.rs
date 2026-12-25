use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::graph::descriptor::AnimationParameterKind;
use crate::graph::node::{AnimationGraph3D, GraphNode};
use crate::graph::parameter::AnimationFloat;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_value::Value;
use glam::Vec3;
use std::sync::Arc;

const A: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(1);
const B: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(2);

fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    layout.bool_names.insert("armed".into(), 0);
    layout.int_names.insert("combo".into(), 0);
    layout.vec3_names.insert("aim".into(), 0);
    layout
}

fn animator() -> Animator3D {
    Animator3D::new(acacia_core::AssetId::NIL, 0, &layout())
}

fn speed(animator: &Animator3D) -> f32 {
    animator.parameters.float(0)
}

fn set(animator: &mut Animator3D, owner: PlaybackOwner, value: f32) {
    assert!(animator.set_owned_parameter(owner, "speed", Value::from_f32(value)));
}

fn set_unowned(animator: &mut Animator3D, value: f32) {
    assert!(animator.set_float(&AnimationFloat::named("speed"), value));
}

#[test]
fn an_override_leaves_with_its_owner_and_the_old_value_returns() {
    let mut animator = animator();
    set_unowned(&mut animator, 3.0);
    set(&mut animator, A, 7.0);
    assert_eq!(speed(&animator), 7.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 3.0);
    assert!(animator.parameter_overrides.is_empty());
}

#[test]
fn a_newer_unowned_write_stands_when_the_owner_exits() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    set_unowned(&mut animator, 5.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 5.0);
    assert!(animator.parameter_overrides.is_empty());
}

#[test]
fn an_older_owner_leaving_does_not_overwrite_a_newer_owner() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    set(&mut animator, B, 9.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 9.0);
    animator.release_owner(B);
    assert_eq!(speed(&animator), 0.0);
}

#[test]
fn the_newer_owner_leaving_reveals_the_older_one() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    set(&mut animator, B, 9.0);
    animator.release_owner(B);
    assert_eq!(speed(&animator), 7.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 0.0);
}

#[test]
fn an_unowned_write_between_overrides_becomes_the_value_to_return_to() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    set_unowned(&mut animator, 5.0);
    set(&mut animator, B, 9.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 9.0);
    animator.release_owner(B);
    assert_eq!(speed(&animator), 5.0);
}

#[test]
fn an_owner_writing_again_replaces_its_value_and_becomes_the_newest() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    set(&mut animator, B, 9.0);
    set(&mut animator, A, 8.0);
    assert_eq!(speed(&animator), 8.0);
    animator.release_owner(B);
    assert_eq!(speed(&animator), 8.0);
    animator.release_owner(A);
    assert_eq!(speed(&animator), 0.0);
}

#[test]
fn every_kind_returns_to_its_old_value() {
    let mut animator = animator();
    assert!(animator.set_owned_parameter(A, "armed", Value::Bool(true)));
    assert!(animator.set_owned_parameter(A, "combo", Value::Int(4)));
    assert!(animator.set_owned_parameter(A, "aim", Value::Vec3(Vec3::X)));
    assert!(animator.parameters.bool_val(0));
    assert_eq!(animator.parameters.int(0), 4);
    assert_eq!(animator.parameters.vec3(0), Vec3::X);
    animator.release_owner(A);
    assert!(!animator.parameters.bool_val(0));
    assert_eq!(animator.parameters.int(0), 0);
    assert_eq!(animator.parameters.vec3(0), Vec3::ZERO);
}

#[test]
fn invalid_writes_change_nothing() {
    let mut animator = animator();
    let float = Value::from_f32(1.0);
    assert!(!animator.set_owned_parameter(PlaybackOwner::NONE, "speed", float.clone()));
    assert!(!animator.set_owned_parameter(A, "missing", float.clone()));
    assert!(!animator.set_owned_parameter(A, "armed", float));
    assert!(!animator.set_owned_parameter(A, "speed", Value::from_f32(f32::NAN)));
    assert!(animator.parameter_overrides.is_empty());
    assert_eq!(speed(&animator), 0.0);
}

#[test]
fn owned_values_are_bounded_but_an_owner_can_still_update_its_own() {
    let mut animator = animator();
    for owner in 1..=MAX_PARAMETER_OVERRIDES as u64 {
        set(
            &mut animator,
            acacia_core::engine::playback_owner_from_raw(owner),
            owner as f32,
        );
    }
    let late = acacia_core::engine::playback_owner_from_raw(1000);
    assert!(!animator.set_owned_parameter(late, "speed", Value::from_f32(1.0)));
    set(&mut animator, A, 2.0);
    assert_eq!(speed(&animator), 2.0);
}

#[test]
fn a_parameter_removed_by_a_graph_reload_drops_its_overrides() {
    let mut animator = animator();
    set(&mut animator, A, 7.0);
    let graph = Arc::new(AnimationGraph3D {
        skeleton_id: acacia_core::AssetId::NIL,
        nodes: vec![GraphNode::RestPose { out: 0 }],
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    });
    animator.sync_to_graph(&graph);
    animator.release_owner(A);
    assert!(animator.parameter_overrides.is_empty());
}

#[test]
fn malformed_override_lists_are_refused() {
    let base = Value::from_f32(0.0);
    let valid = OverriddenParameter {
        name: "speed".into(),
        base,
        entries: vec![(A, Value::from_f32(1.0))],
    };
    assert!(is_valid(std::slice::from_ref(&valid)));
    for mutate in [
        |stack: &mut OverriddenParameter| stack.entries.clear(),
        |stack: &mut OverriddenParameter| stack.entries[0].0 = PlaybackOwner::NONE,
        |stack: &mut OverriddenParameter| stack.entries[0].1 = Value::Int(1),
        |stack: &mut OverriddenParameter| stack.entries[0].1 = Value::from_f32(f32::NAN),
        |stack: &mut OverriddenParameter| stack.base = Value::from_f32(f32::INFINITY),
    ] {
        let mut stack = valid.clone();
        mutate(&mut stack);
        assert!(!is_valid(&[stack]));
    }
    let too_many = vec![valid; MAX_PARAMETER_OVERRIDES + 1];
    assert!(!is_valid(&too_many));
}

#[test]
fn a_layout_says_how_it_declares_a_name() {
    let mut layout = layout();
    layout.trigger_names.insert("go".into(), 0);

    assert_eq!(layout.kind_of("speed"), Some(AnimationParameterKind::Float));
    assert_eq!(layout.kind_of("armed"), Some(AnimationParameterKind::Bool));
    assert_eq!(layout.kind_of("combo"), Some(AnimationParameterKind::Int));
    assert_eq!(layout.kind_of("go"), Some(AnimationParameterKind::Trigger));
    assert_eq!(layout.kind_of("aim"), Some(AnimationParameterKind::Vec3));
    assert_eq!(layout.kind_of("nope"), None);
}

#[test]
fn a_graph_is_pending_only_while_it_can_still_arrive() {
    let id = AssetId::new();
    let mut waiting = Animator3D::new(id, 0, &layout());
    let empty = AssetServer::new();
    assert!(!animator().is_graph_pending(&empty), "no graph is named");
    assert!(!waiting.is_graph_pending(&empty), "nothing can load it");

    let mut cataloged = AssetServer::new();
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/graph.acaciadata\"]\n",
        AnimationGraph3D::TYPE_NAME
    );
    cataloged.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    assert!(waiting.is_graph_pending(&cataloged), "a load can start");

    let handle = Handle::<AnimationGraph3D>::new(id);
    waiting.set_graph_handle(handle.clone());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(waiting.is_graph_pending(&empty), "a load is running");

    assert!(acacia_loader::engine::handle_set_missing(&handle));
    assert!(!waiting.is_graph_pending(&cataloged), "the load ended");

    let graph = Arc::new(AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![GraphNode::RestPose { out: 0 }],
        parameter_layout: layout(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    });
    let mut synced = Animator3D::new(id, 0, &layout());
    synced.sync_to_graph(&graph);
    assert!(!synced.is_graph_pending(&cataloged), "the graph arrived");
}
