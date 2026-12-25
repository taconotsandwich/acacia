use std::sync::Arc;

use acacia_animation_core::ParameterLayout;
use acacia_animation_core::engine::{
    parameter_layout_bool_names_mut, parameter_layout_float_names_mut, parameter_layout_int_names_mut,
    parameter_layout_vec3_names_mut,
};
use acacia_core::playback::PlaybackOwner;
use acacia_core::{Asset, AssetId};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_value::Value;

use super::*;
use crate::graph::node::{AnimationGraph3D, GraphNode};

const A: PlaybackOwner = acacia_core::engine::playback_owner_from_raw(1);

fn layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    parameter_layout_bool_names_mut(&mut layout).insert("armed".into(), 0);
    parameter_layout_int_names_mut(&mut layout).insert("combo".into(), 0);
    parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    layout
}

fn animator() -> Animator3D {
    Animator3D::new(AssetId::NIL, 0, &layout())
}

#[test]
fn a_parameter_removed_by_a_graph_reload_drops_its_overrides() {
    let mut animator = animator();
    assert!(animator.set_owned_parameter(A, "speed", Value::from_f32(7.0)));
    let graph = Arc::new(AnimationGraph3D {
        skeleton_id: AssetId::NIL,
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
