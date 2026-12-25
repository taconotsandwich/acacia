use acacia_app::{App, MinimalPlugins};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistoryEntry};
use acacia_ecs::{FrameExecution, World};
use acacia_inspection::{GraphRevision, InspectionProvider, InspectionRecord, InspectionRegistry};
use acacia_loader::Handle;
use uuid::Uuid;

use crate::components::Animator3D;
use crate::graph::descriptor::AnimationGraphDescriptor;
use crate::graph::descriptor::AnimationNodeDescriptor;
use crate::graph::descriptor::compile_descriptor;
use crate::graph::node::AnimationGraph3D;
use crate::inspection::{
    ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection, AnimatorInspectionProvider,
};
use crate::runtime_plugin::AnimationRuntimePlugin;
use acacia_animation_core::AnimationNodeId;

fn loaded_graph() -> (Handle<AnimationGraph3D>, u64) {
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::new(),
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();
    let revision = graph.revision().unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
    (handle, revision)
}

fn record_of<'a>(app: &App, records: &'a [InspectionRecord], entity: acacia_ecs::Entity) -> &'a InspectionRecord {
    let id = app.world.get_entity_id(entity).expect("the recorder named it");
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

#[test]
fn a_session_not_prepared_for_inspection_has_nothing_to_report() {
    let world = World::new();
    assert_eq!(AnimatorInspectionProvider.capture(&world, &[]).unwrap(), Vec::new());
}

#[test]
fn an_animator_reads_under_its_entity_with_the_graph_revision_it_runs() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    let animators = registry
        .provider(ANIMATION3D_INSPECTION_DOMAIN)
        .expect("AnimationRuntimePlugin must register the animator inspection provider");
    animators.prepare(&mut app);

    let (graph, revision) = loaded_graph();
    let graph_id = graph.id();
    let pending = Handle::<AnimationGraph3D>::new(AssetId::new());
    let pending_id = pending.id();
    let running = app.world.spawn();
    app.world.add_component(running, Animator3D::from_graph_handle(graph));
    let waiting = app.world.spawn();
    app.world.add_component(waiting, Animator3D::from_graph_handle(pending));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = animators.capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 3, "one per animator and the history");

    let record = record_of(&app, &records, running);
    assert_eq!(
        record.identity.graph_revision,
        Some(GraphRevision {
            graph: graph_id.value(),
            revision,
        })
    );
    assert_eq!(record.identity.execution, None);
    assert_eq!(record.identity.source_node, None);
    let reading: AnimatorInspection = typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload).unwrap();
    assert_eq!(reading.graph, graph_id);
    assert_eq!(reading.graph_revision, Some(revision));

    let record = record_of(&app, &records, waiting);
    assert_eq!(
        record.identity.graph_revision, None,
        "a graph that has not loaded has no revision to name"
    );
    let reading: AnimatorInspection = typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload).unwrap();
    assert_eq!(reading.graph, pending_id);
    assert_eq!(reading.graph_revision, None);

    assert_eq!(history(&records), Vec::new());
}
