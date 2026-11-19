//! The providers reading a world the way a session's recorders leave it: each animator under its
//! entity, and the history under the nil entity. Real sessions are covered by the play child's own
//! tests.

use acacia_animation2d::{AnimationPlugin2D, Animator2D, SpriteAnimationClip};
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
use acacia_core::playback::{
    PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackHandle, PlaybackHistoryEntry,
    PlaybackHistoryEvent, PlaybackOwner, PlaybackRow, SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_ecs::{Entity, FrameExecution, World};
use acacia_editor_play::{GraphRevision, InspectionRecord};
use acacia_editor_runtime::{INSPECTION_PROVIDERS, InspectionProvider};
use acacia_loader::Handle;
use uuid::Uuid;

use super::{AnimatorInspectionProvider, SpriteInspectionProvider};

/// An app that runs the animators, prepared for inspection by `provider`.
fn session(provider: &dyn InspectionProvider) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    app.add_plugin(AnimationPlugin2D);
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
fn linking_this_crate_registers_both_providers() {
    let mut domains = INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider().domain().to_owned())
        .collect::<Vec<_>>();
    domains.sort();
    let mut expected = [
        ANIMATION3D_INSPECTION_DOMAIN,
        SPRITE_PLAYBACK_INSPECTION_DOMAIN,
    ];
    expected.sort();

    assert_eq!(domains, expected);
}

#[test]
fn a_session_not_prepared_for_inspection_has_nothing_to_report() {
    let world = World::new();

    assert_eq!(
        AnimatorInspectionProvider.capture(&world, &[]),
        Ok(Vec::new())
    );
    assert_eq!(
        SpriteInspectionProvider.capture(&world, &[]),
        Ok(Vec::new())
    );
}

#[test]
fn an_animator_reads_under_its_entity_with_the_graph_revision_it_runs() {
    let mut app = session(&AnimatorInspectionProvider);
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

    let records = AnimatorInspectionProvider.capture(&app.world, &[]).unwrap();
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

#[test]
fn a_sprite_animator_reads_as_its_rows_and_its_start_reaches_the_history() {
    let mut app = session(&SpriteInspectionProvider);
    let clip = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let clip_id = clip.id();
    let entity = app.world.spawn();
    app.world.add_component(entity, Animator2D::new(clip));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = SpriteInspectionProvider.capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 2, "one for the animator and the history");

    let record = record_of(&app, &records, entity);
    assert_eq!(record.identity.graph_revision, None);
    let rows: Vec<PlaybackRow> =
        typed_payload::decode(PLAYBACK_ROWS_PAYLOAD, &record.payload).unwrap();
    let [row] = rows.as_slice() else {
        panic!("one row, not {rows:?}");
    };
    assert_eq!(row.handle, PlaybackHandle::INVALID);
    assert_eq!(row.asset, Some(clip_id));

    let history = history(&records);
    let [entry] = history.as_slice() else {
        panic!("one entry, not {history:?}");
    };
    assert_eq!(entry.entity, record.identity.entity);
    assert_eq!(
        entry.event,
        PlaybackHistoryEvent::Started {
            handle: PlaybackHandle::INVALID,
            owner: PlaybackOwner::NONE,
            asset: Some(clip_id),
        }
    );
}
