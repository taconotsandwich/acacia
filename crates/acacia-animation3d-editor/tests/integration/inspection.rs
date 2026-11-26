use super::provider;
use acacia_animation3d::AnimationRuntimePlugin;
use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::descriptor::{
    AnimationGraphDescriptor, AnimationNodeDescriptor, AnimationNodeId, compile_descriptor,
};
use acacia_animation3d::graph::node::AnimationGraph;
use acacia_animation3d::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection,
};
use acacia_app::{App, MinimalPlugins};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistoryEntry};
use acacia_ecs::{Entity, FrameExecution, World};
use acacia_editor_play::GraphRevision;
use acacia_editor_play::InspectionRecord;
use acacia_editor_runtime::InspectionProvider;
use acacia_loader::Handle;
use uuid::Uuid;
fn session(provider: &dyn InspectionProvider) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    provider.prepare(&mut app);
    app
}
/// The record answered for `entity`, under the id the recorder gave it.
fn record_of<'a>(
    app: &App,
    records: &'a [InspectionRecord],
    entity: Entity,
) -> &'a InspectionRecord {
    let id = app
        .world
        .get_entity_id(entity)
        .expect("the recorder named it");
    records
        .iter()
        .find(|record| record.identity.entity == id)
        .unwrap_or_else(|| panic!("no record for {id}"))
}

fn history(records: &[InspectionRecord]) -> Vec<PlaybackHistoryEntry> {
    let last = records.last().expect("every answer ends with the history");
    assert_eq!(last.identity.entity, Uuid::nil());
    assert_eq!(last.identity.graph_revision, None);
    typed_payload::decode(PLAYBACK_HISTORY_PAYLOAD, &last.payload).unwrap()
}

/// A graph that holds the rest pose, loaded under a fresh id.
fn loaded_graph() -> (Handle<AnimationGraph>, u64) {
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::new(),
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::RestPose {
            id: AnimationNodeId(1),
        }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();
    let revision = graph.revision().unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(graph));
    (handle, revision)
}

#[test]
fn a_session_not_prepared_for_inspection_has_nothing_to_report() {
    let world = World::new();
    assert_eq!(
        provider(ANIMATION3D_INSPECTION_DOMAIN).capture(&world, &[]),
        Ok(Vec::new())
    );
}
#[test]
fn an_animator_reads_under_its_entity_with_the_graph_revision_it_runs() {
    let animators = provider(ANIMATION3D_INSPECTION_DOMAIN);
    let mut app = session(&*animators);
    let (graph, revision) = loaded_graph();
    let graph_id = graph.id();
    let pending = Handle::<AnimationGraph>::new(AssetId::new());
    let pending_id = pending.id();
    let running = app.world.spawn();
    app.world
        .add_component(running, Animator3D::from_graph_handle(graph));
    let waiting = app.world.spawn();
    app.world
        .add_component(waiting, Animator3D::from_graph_handle(pending));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = animators.capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 3, "one per animator and the history");

    let record = record_of(&app, &records, running);
    assert_eq!(
        record.identity.graph_revision,
        Some(GraphRevision {
            graph: graph_id.uuid(),
            revision,
        })
    );
    assert_eq!(record.identity.execution, None);
    assert_eq!(record.identity.source_node, None);
    let reading: AnimatorInspection =
        typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload).unwrap();
    assert_eq!(reading.graph, graph_id);
    assert_eq!(reading.graph_revision, Some(revision));

    let record = record_of(&app, &records, waiting);
    assert_eq!(
        record.identity.graph_revision, None,
        "a graph that has not loaded has no revision to name"
    );
    let reading: AnimatorInspection =
        typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload).unwrap();
    assert_eq!(reading.graph, pending_id);
    assert_eq!(reading.graph_revision, None);

    assert_eq!(history(&records), Vec::new());
}
