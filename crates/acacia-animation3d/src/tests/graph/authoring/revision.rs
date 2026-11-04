//! An editor compares a running graph with the document it came from: compiling
//! the document must give the revision and the node ids the loaded output reports.

use acacia_core::AssetId;
use acacia_graph::GraphDocument;
use acacia_loader::{AssetLoader, LoadContext};

use crate::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, compile_authored_animation_graph,
};
use crate::graph::descriptor::AnimationGraphLoader;

use super::builders::*;
use super::nodes_basic::{asset, play_clip};

#[test]
fn a_document_has_the_revision_of_its_loaded_output() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("idle"), None);
    builder.output(&play);

    let output = compile(&builder.graph).expect("compile authored Animation Graph");
    let loaded = AnimationGraphLoader
        .load(&output.bytes, &mut LoadContext::new(AssetId::new()))
        .expect("load authored Animation Graph");
    let authored =
        compile_authored_animation_graph(&builder.graph).expect("compile authored Animation Graph");
    assert_eq!(
        authored.graph.revision().unwrap(),
        loaded.revision().unwrap()
    );
}

#[test]
fn another_clip_is_another_revision() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("idle"), None);
    builder.output(&play);
    let revision = |graph: &GraphDocument| {
        compile_authored_animation_graph(graph)
            .expect("compile authored Animation Graph")
            .graph
            .revision()
            .unwrap()
    };

    let idle = revision(&builder.graph);
    assert_eq!(idle, revision(&builder.graph));

    builder
        .node_mut(play.id)
        .properties
        .insert(key(Keys::PROPERTY_CLIP), asset_value(asset("walk")));
    assert_ne!(idle, revision(&builder.graph));
}

#[test]
fn a_running_node_id_resolves_to_its_authored_node() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("idle"), None);
    builder.output(&play);

    let authored =
        compile_authored_animation_graph(&builder.graph).expect("compile authored Animation Graph");
    let running: Vec<u32> = authored
        .graph
        .state_metadata
        .iter()
        .map(|metadata| metadata.source_id)
        .filter(|source| *source != 0)
        .collect();
    assert_eq!(running, [1]);
    assert_eq!(authored.source_node(1), Some(play.id));
    assert_eq!(authored.source_node(2), None);
}
